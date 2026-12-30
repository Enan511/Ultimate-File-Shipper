pub mod archive;
pub mod auth;
pub mod files;
pub mod library;
pub mod range;
pub mod server;
pub mod state;
pub mod streaming;
pub mod tunnel;

#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
pub use desktop::run;
