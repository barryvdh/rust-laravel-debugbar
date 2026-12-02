//! Debug bar for [Laravel for Rust](https://github.com/laravel/rust) applications,
//! built on the framework-agnostic [`debugbar`] crate.
//!
//! Register the provider in `src/app.rs`:
//!
//! ```no_run
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(laravel_debugbar::DebugbarServiceProvider);
//! });
//! ```
//!
//! While `APP_DEBUG` is on, every HTML page gets the bar, showing the request,
//! its log messages, database queries, reported errors and timings.

mod config;
mod current;
mod logging;
mod provider;
#[cfg(feature = "database")]
mod queries;

pub use debugbar::axum::Debugbar;
pub use debugbar::{self, DebugBar};

pub use crate::config::DebugbarConfig;
pub use crate::current::{current, debugbar};
pub use crate::logging::MessagesLayer;
pub use crate::provider::DebugbarServiceProvider;
