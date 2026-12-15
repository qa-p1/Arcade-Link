//! Arcade Link: how the Arcade apps find each other and talk.
//!
//! A protocol and a small library, not a process:
//!
//! - [`registry`]: which apps are installed and what they can do (one
//!   manifest JSON file per app, cached by modification time);
//! - [`endpoint`] + [`transport`]: whether an app is running and where to
//!   connect (an endpoint file plus a Unix socket or Windows named pipe);
//! - [`wire`]: newline-delimited JSON messages;
//! - [`content`]: the shared content types;
//! - [`handoff`]: private files for in-memory content;
//! - [`server`] / [`client`] / [`oneshot`]: serving and calling actions;
//! - [`engines`] (feature `engines`): helper programs found or downloaded
//!   once for every app (Tesseract);
//! - [`search`] / [`rank`] (Link 1.4): search providers, merging, and the
//!   shared ranking with local frecency and aliases;
//! - [`perf`] (Link 1.4): first-frame timing for PERF-3;
//! - [`presence`]: an app's manifest and server, kept in step with its
//!   "Connect with other Arcade apps" switch.
//!
//! The core is synchronous: one accept thread blocked in `accept`, a thread
//! per connection, no timers, no polling. See `SPEC.md` for the protocol.

pub mod accelerator;
pub mod app;
pub mod catalog;
pub mod childenv;
pub mod client;
pub mod content;
#[cfg(feature = "design")]
pub mod design;
pub mod diagnostics;
pub mod endpoint;
#[cfg(feature = "engines")]
pub mod engines;
pub mod error;
pub mod form;
pub mod handoff;
pub mod hotkeys;
#[cfg(feature = "install")]
pub mod install;
pub mod logs;
pub mod manifest;
pub mod offers;
pub mod oneshot;
pub mod paths;
pub mod perf;
pub mod presence;
pub mod process;
pub mod rank;
pub mod receipt;
pub mod registry;
#[cfg(feature = "release")]
pub mod release;
pub mod runtime;
pub mod search;
pub mod server;
pub mod shortcuts;
#[cfg(feature = "sound")]
pub mod sound;
pub mod transport;
#[cfg(feature = "trayhost")]
pub mod trayhost;
pub mod wire;

pub use client::{invoke_action, AppState, CallOptions, Client};
pub use content::Content;
pub use error::{ErrorCode, LinkError};
pub use handoff::Handoff;
pub use manifest::{ids, Action, Manifest};
pub use paths::Locations;
pub use presence::Presence;
pub use registry::{Registry, SharedRegistry};
pub use search::{SearchAction, SearchItem, SearchProvider, SearchQuery, SearchRunReply, SearchRunRequest};
pub use server::{Handler, InvokeContext, Job, JobTicket, Reply, Server, ServerConfig};
pub use wire::{InvokeRequest, InvokeResult, JobProgress, PeerInfo};
