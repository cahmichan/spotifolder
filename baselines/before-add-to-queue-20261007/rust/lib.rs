pub mod auth;
pub mod db;
pub mod error;
pub mod history;
pub mod lastfm;
pub mod library;
pub mod perf;
pub mod queue;
pub mod radio;
pub mod spotify;
pub mod windows_prefs;

pub fn data_dir() -> std::path::PathBuf {
    std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("spotifolder")
}
