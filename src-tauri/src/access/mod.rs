//! Device-code access: how a peer proves it knows this device's password.
//!
//! * `code` / `address` — the device code and the LAN address it encodes
//! * `key` / `protect` — password-derived keys and at-rest protection
//! * `state` — the persisted configuration of this device
//! * `client` — authenticating against a remote device
//! * `server` / `request` / `display` — serving authentication and pairing

mod address;
mod client;
mod code;
mod display;
mod key;
mod protect;
mod request;
mod server;
mod state;
#[cfg(test)]
mod tests;

pub use client::authorize;
pub use code::{decode_address, validate_code};
pub(crate) use protect::{protect_password, unprotect_password};
pub(crate) use server::{AccessServer, PairHandler};
pub use state::AccessState;
#[cfg(test)]
#[allow(unused_imports)]
pub use {code::encode_address, key::password_key};

use std::time::Duration;

const ACCESS_PORT: u16 = 47991;
const MAX_CONNECTIONS: usize = 8;
const MAX_REQUEST_HEADERS: usize = 8192;
const MAX_REQUEST_BODY: usize = 1024;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);
const RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_CONNECTIONS_PER_WINDOW: u8 = 10;
const MAX_REPORTED_DISPLAYS: u32 = 32;
