//! Client side: connects to a sharing device and drives the native stream engine.

mod connect;
pub mod engine;
mod monitor;
mod session;

pub use connect::connect_password;
pub use session::ClientRuntime;
