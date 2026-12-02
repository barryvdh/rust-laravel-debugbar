use laravel::config::{Config, Section};

/// The debug bar's settings, read from the environment.
#[derive(Debug, Clone, Section)]
pub struct DebugbarConfig {
    /// Turns the bar on or off. Without it, the bar follows `APP_DEBUG`.
    #[env("DEBUGBAR_ENABLED")]
    pub enabled: Option<bool>,

    /// The path the bar serves its assets and stored requests under.
    #[env("DEBUGBAR_PREFIX", default = "/_debugbar")]
    pub prefix: String,

    /// A directory to keep collected requests in. Without it, the last 100
    /// requests are kept in memory.
    #[env("DEBUGBAR_STORAGE_PATH")]
    pub storage_path: Option<String>,

    /// Queries slower than this many milliseconds are marked as slow.
    #[env("DEBUGBAR_SLOW_QUERY_MS", default = 100)]
    pub slow_query_ms: u32,
}

impl DebugbarConfig {
    pub(crate) fn is_enabled(config: &Config) -> bool {
        config.section::<Self>().enabled.unwrap_or(config.app.debug)
    }
}
