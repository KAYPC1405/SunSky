use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub album_title: Option<String>,
    pub thumbnail_bytes: Option<Vec<u8>>,
    pub is_playing: bool,
    pub source_app: String,
    pub has_media: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub can_seek: bool,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album_title: None,
            thumbnail_bytes: None,
            is_playing: false,
            source_app: String::new(),
            has_media: false,
            position_ms: 0,
            duration_ms: 0,
            can_seek: false,
        }
    }
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{get_current_media, next, open_path, play_pause, previous, reveal_in_explorer, seek};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{get_current_media, next, open_path, play_pause, previous, reveal_in_explorer, seek};

#[cfg(not(any(windows, target_os = "linux")))]
mod fallback {
    use super::MediaInfo;
    pub fn get_current_media() -> MediaInfo {
        MediaInfo::default()
    }
    pub fn play_pause() {}
    pub fn next() {}
    pub fn previous() {}
    pub fn seek(_position_ms: u64) {}
    pub fn reveal_in_explorer(_path: &str) {}
    pub fn open_path(_path: &str) {}
}

#[cfg(not(any(windows, target_os = "linux")))]
pub use fallback::{get_current_media, next, open_path, play_pause, previous, reveal_in_explorer, seek};
