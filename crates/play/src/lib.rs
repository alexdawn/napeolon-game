//! Human play: a local HTTP server that runs games with human seats (hot seat, or against AIs)
//! and serves the browser UI (`viewer/play.html`). See docs/tasks/human-player.md.
//!
//! - `prompt`: the choices offered to a human (ranges, not just the canonical legal actions)
//! - `session`: a game on its own thread, with a `HumanAgent` per human seat and a log tee
//! - `attitudes`: difficulty and AI personalities (docs/attitudes.md)
//! - `api`: the JSON API, independent of the transport
//! - `http`: a minimal std-only HTTP server for the API and static files

pub mod api;
pub mod attitudes;
pub mod http;
pub mod napoleonic;
pub mod prompt;
pub mod session;
