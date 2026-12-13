//! Manual check of `hotkeys::record` (Windows): `ARCADE_DEBUG_HOTKEYS=1 cargo run --example record-probe`, then
//! press a chord within five seconds. A console has no window of this process in front, so the recorder reports
//! Cancel; the debug lines show what the hook saw.
fn main() {
    let Some(rec) = arcade_link::hotkeys::record() else {
        eprintln!("no recorder on this platform");
        return;
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < end {
        if let Some(e) = rec.try_next() {
            println!("{e:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
