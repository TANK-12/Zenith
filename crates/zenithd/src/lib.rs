//! zenithd, Zenith's core service.
//!
//! One local server on 127.0.0.1, plus an optional reach port for paired
//! phones and browsers on the home network or Tailscale (ADR-010, off
//! unless the `reach.lan` setting is on), that serves the web faces and owns
//! what must never break: settings with one-move undo, recorded wishes and
//! asks, search, and the recovery page that works without JavaScript. It
//! keeps its state in plain files under its home folder and uses
//! zenith-core's undo store for versioned units. Standard library only.

pub mod behaviour;
pub mod calc;
pub mod changes;
pub mod config;
pub mod core;
pub mod crypto;
pub mod desk;
pub mod devices;
pub mod faces;
pub mod forge;
pub mod fuzzy;
pub mod health;
pub mod http;
pub mod import;
pub mod json;
pub mod media;
pub mod mods;
pub mod music;
pub mod nl;
pub mod picks;
pub mod pkg_verify;
pub mod records;
pub mod recovery;
pub mod scrimmage;
pub mod search;
pub mod seed;
pub mod server;
pub mod settings;
pub mod signin;
pub mod studio;
pub mod sysinfo;
pub mod updates;
pub mod util;
pub mod wish;

pub use config::Config;
pub use server::Server;

/// The crate's name, for logs and the map.
pub const NAME: &str = "zenithd";

#[cfg(test)]
mod tests;
