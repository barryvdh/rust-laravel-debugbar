use laravel::config::app::Environment;
use laravel::config::{Config, Section};

/// The debug bar's settings, read from the environment.
#[derive(Debug, Clone, Section)]
pub struct DebugbarConfig {
    /// Turns the bar on or off, whatever the environment. Without it, the bar
    /// follows `APP_DEBUG`, and stays off in `production` and `testing`.
    #[env("DEBUGBAR_ENABLED")]
    pub enabled: Option<bool>,

    /// The path the bar serves its assets and stored requests under.
    #[env("DEBUGBAR_PREFIX", default = "/_debugbar")]
    pub prefix: String,

    /// Where collected requests are kept: `file` or `memory`. Files survive
    /// the restarts of a development server; memory keeps the last 100 requests.
    #[env("DEBUGBAR_STORAGE", default = "file")]
    pub storage: String,

    /// The directory for file storage. Without it, `storage/debugbar`.
    #[env("DEBUGBAR_STORAGE_PATH")]
    pub storage_path: Option<String>,

    /// Stored requests older than this many hours are deleted.
    #[env("DEBUGBAR_STORAGE_HOURS", default = 24)]
    pub storage_hours: u32,

    /// Lets every address read the stored requests. Without it, only local and
    /// private addresses can.
    #[env("DEBUGBAR_OPEN_STORAGE", default = false)]
    pub open_storage: bool,

    /// Shows the session's data, with tokens masked.
    #[env("DEBUGBAR_COLLECT_SESSION", default = true)]
    pub collect_session: bool,

    /// The editor that file links open, such as `vscode`, `phpstorm`, `cursor` or `zed`.
    #[env("DEBUGBAR_EDITOR")]
    pub editor: Option<String>,

    /// Queries slower than this many milliseconds are marked as slow.
    #[env("DEBUGBAR_SLOW_QUERY_MS", default = 100)]
    pub slow_query_ms: u32,
}

impl DebugbarConfig {
    pub(crate) fn is_enabled(config: &Config) -> bool {
        let default = config.app.debug
            && !matches!(
                config.app.env,
                Environment::Production | Environment::Testing
            );

        config.section::<Self>().enabled.unwrap_or(default)
    }
}
