//! Link 1.4 search provider methods over a real connection.

use arcade_link::search::{self, SearchAction, SearchItem, SearchQuery, SearchRunReply, SearchRunRequest};
use arcade_link::{
    wire::method, Action, Client, ErrorCode, Handler, InvokeContext, InvokeRequest, LinkError, Locations, PeerInfo, Reply, Server, ServerConfig,
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Provider {
    advertise: bool,
    delay: Duration,
    seen: Mutex<Vec<String>>,
}

fn items() -> Vec<SearchItem> {
    vec![
        SearchItem::new("firefox", "Firefox", "app").action(SearchAction::new("open", "Open").default_action()),
        SearchItem::new("files", "Files", "app").action(SearchAction::new("open", "Open")),
        // Invalid (no actions): the server leaves it out.
        SearchItem::new("broken", "Broken", "app"),
    ]
}

impl Handler for Provider {
    fn methods(&self) -> Vec<String> {
        if self.advertise {
            vec![method::SEARCH_QUERY.into(), method::SEARCH_RUN.into()]
        } else {
            vec![]
        }
    }
    fn describe(&self) -> Vec<Action> {
        vec![]
    }
    fn invoke(&self, _: InvokeRequest, _: &InvokeContext) -> Result<Reply, LinkError> {
        Err(LinkError::unsupported("none"))
    }
    fn search_query(&self, query: &SearchQuery) -> Result<Vec<SearchItem>, LinkError> {
        std::thread::sleep(self.delay);
        self.seen.lock().unwrap().push(format!("{}|{}", query.query, query.context.source));
        let all = items();
        let order = arcade_link::rank::order_items(&query.query, &all, |_| vec![], |_| 0.0);
        Ok(order.into_iter().map(|i| all[i].clone()).collect())
    }
    fn search_run(&self, request: &SearchRunRequest) -> Result<SearchRunReply, LinkError> {
        // Re-resolve by id; never trust the caller's copy.
        let item = items().into_iter().find(|i| i.id == request.item && i.is_valid()).ok_or_else(|| LinkError::not_found("gone"))?;
        if !item.actions.iter().any(|a| a.id == request.action) {
            return Err(LinkError::not_found("no such action"));
        }
        self.seen.lock().unwrap().push(format!("run {} {} {}", request.item, request.action, request.context.reason));
        Ok(SearchRunReply::Done)
    }
}

fn start(provider: Arc<Provider>) -> (Server, Locations, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("al-search-{}", arcade_link::endpoint::new_token().unwrap()));
    let loc = Locations::under(&root);
    let server = Server::start(ServerConfig { locations: loc.clone(), app: PeerInfo { id: "arcade.control".into(), version: "1".into() } }, provider).unwrap();
    (server, loc, root)
}

fn me() -> PeerInfo {
    PeerInfo { id: "arcade.find".into(), version: "1".into() }
}

#[test]
fn live_provider_answers_and_runs() {
    let provider = Arc::new(Provider { advertise: true, delay: Duration::ZERO, seen: Mutex::new(vec![]) });
    let (server, loc, root) = start(provider.clone());
    let mut c = Client::connect(&loc, "arcade.control", &me()).unwrap();
    assert!(c.describe_full().unwrap().supports(method::SEARCH_QUERY));
    let rows = c.search_query(&SearchQuery::new("fi", "arcade.find"), search::CALLER_BUDGET).unwrap();
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["files", "firefox"]);
    let rows = c.search_query(&SearchQuery::new("", "arcade.find").limit(1), search::CALLER_BUDGET).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(provider.seen.lock().unwrap()[0], "fi|arcade.find");

    let pick = &rows[0];
    let reply = c.search_run(&SearchRunRequest::new(&pick.id, "open", "arcade.find"), Some(pick)).unwrap();
    assert_eq!(reply, SearchRunReply::Done);
    let err = c.search_run(&SearchRunRequest::new("broken", "open", "arcade.find"), None).unwrap_err();
    assert!(err.is_not_found(), "{err:?}");
    let err = c.search_run(&SearchRunRequest::new("files", "delete", "arcade.find"), None).unwrap_err();
    assert!(err.is_not_found());

    // Malformed params never reach the handler.
    let before = provider.seen.lock().unwrap().len();
    let err = c.call(method::SEARCH_QUERY, json!({"query": 5})).unwrap_err();
    assert_eq!((err.code, err.reason.as_deref()), (ErrorCode::Denied, Some("invalid_params")));
    let err = c.call(method::SEARCH_RUN, json!({"item": {"title": "x"}, "action": "open"})).unwrap_err();
    assert_eq!(err.reason.as_deref(), Some("invalid_params"));
    assert_eq!(provider.seen.lock().unwrap().len(), before);

    // The free function used by callers.
    let rows = search::query_app(&loc, "arcade.control", &me(), &SearchQuery::new("firefox", "arcade.find"), search::CALLER_BUDGET).unwrap();
    assert_eq!(rows[0].id, "firefox");
    drop(c);
    drop(server);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn unadvertised_search_is_unsupported() {
    let (server, loc, root) = start(Arc::new(Provider { advertise: false, delay: Duration::ZERO, seen: Mutex::new(vec![]) }));
    let mut c = Client::connect(&loc, "arcade.control", &me()).unwrap();
    assert!(!c.describe_full().unwrap().supports(method::SEARCH_QUERY));
    assert!(c.search_query(&SearchQuery::new("x", "arcade.find"), search::CALLER_BUDGET).unwrap_err().is_unsupported());
    assert!(c.search_run(&SearchRunRequest::new("x", "open", "arcade.find"), None).unwrap_err().is_unsupported());
    drop(c);
    drop(server);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_slow_provider_is_given_up_on_and_the_connection_still_works() {
    let (server, loc, root) = start(Arc::new(Provider { advertise: true, delay: Duration::from_millis(400), seen: Mutex::new(vec![]) }));
    let mut c = Client::connect(&loc, "arcade.control", &me()).unwrap();
    let t = Instant::now();
    let err = c.search_query(&SearchQuery::new("fi", "arcade.find"), Duration::from_millis(120)).unwrap_err();
    assert_eq!(err.code, ErrorCode::Timeout, "{err:?}");
    assert!(t.elapsed() < Duration::from_millis(350), "{:?}", t.elapsed());
    // The late answer is skipped; the next call gets its own.
    let rows = c.search_query(&SearchQuery::new("firefox", "arcade.find"), Duration::from_secs(5)).unwrap();
    assert_eq!(rows[0].id, "firefox");
    drop(c);
    drop(server);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn shortcut_used_reaches_app_event_subscribers() {
    let (server, loc, root) = start(Arc::new(Provider { advertise: false, delay: Duration::ZERO, seen: Mutex::new(vec![]) }));
    let mut c = Client::connect(&loc, "arcade.control", &me()).unwrap();
    c.subscribe(&[method::APP_EVENT]).unwrap();
    server.publish_shortcut_used("toggle");
    let m = c.next_notification(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(m.params(), &json!({"app": "arcade.control", "event": "shortcut.used", "data": {"text": "toggle"}}));
    assert_eq!(arcade_link::manifest::EventInfo::shortcut_used("Arcade Control").title, "Arcade Control shortcut pressed");
    drop(c);
    drop(server);
    let _ = std::fs::remove_dir_all(root);
}
