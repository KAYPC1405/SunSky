use super::MediaInfo;
use mpris::{PlaybackStatus, PlayerFinder};
use std::path::Path;
use std::time::Duration;

fn find_active_player() -> Option<mpris::Player> {
    let finder = PlayerFinder::new().ok()?;
    finder.find_active().ok()
}

pub fn get_current_media() -> MediaInfo {
    let Some(player) = find_active_player() else {
        return MediaInfo::default();
    };

    let source_app = player.identity().to_string();
    let is_playing = player
        .get_playback_status()
        .map(|s| s == PlaybackStatus::Playing)
        .unwrap_or(false);

    let metadata = player.get_metadata().ok();
    let title = metadata
        .as_ref()
        .and_then(|m| m.title())
        .unwrap_or("")
        .to_string();
    let artist = metadata
        .as_ref()
        .and_then(|m| m.artists())
        .map(|list| list.join(", "))
        .unwrap_or_default();
    let album_title = metadata
        .as_ref()
        .and_then(|m| m.album_name())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());

    let duration_ms = metadata
        .as_ref()
        .and_then(|m| m.length())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let position_ms = player
        .get_position()
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let can_seek = duration_ms > 0 && player.can_seek().unwrap_or(false);

    // Optional local file:// art_url support
    let thumbnail_bytes = metadata
        .as_ref()
        .and_then(|m| m.art_url())
        .and_then(|url| url.strip_prefix("file://"))
        .and_then(|path| std::fs::read(path).ok());

    MediaInfo {
        title,
        artist,
        album_title,
        thumbnail_bytes,
        is_playing,
        source_app,
        has_media: true,
        position_ms,
        duration_ms,
        can_seek,
    }
}

pub fn play_pause() {
    if let Some(player) = find_active_player() {
        let _ = player.play_pause();
    }
}

pub fn next() {
    if let Some(player) = find_active_player() {
        let _ = player.next();
    }
}

pub fn previous() {
    if let Some(player) = find_active_player() {
        let _ = player.previous();
    }
}

pub fn seek(position_ms: u64) {
    if let Some(player) = find_active_player() {
        if let Ok(track_id) = player.get_metadata().and_then(|m| {
            m.track_id()
                .ok_or_else(|| mpris::DBusError::Miscellaneous("No track id".to_string()))
        }) {
            let _ = player.set_position(track_id, &Duration::from_millis(position_ms));
        }
    }
}

pub fn reveal_in_explorer(path: &str) {
    if let Some(parent) = Path::new(path).parent() {
        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
    }
}

pub fn open_path(path: &str) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// Helper to install/remove XDG autostart entry at `~/.config/autostart/sunsky.desktop`
#[allow(dead_code)]
pub fn set_autostart(enabled: bool, exec_path: &str) -> Result<(), String> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    let autostart_dir = Path::new(&home).join(".config").join("autostart");
    let desktop_file = autostart_dir.join("sunsky.desktop");
    if enabled {
        std::fs::create_dir_all(&autostart_dir).map_err(|e| e.to_string())?;
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=SunSky\nComment=SunSky Dynamic Island\nExec={exec_path}\nIcon=sunsky\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        std::fs::write(&desktop_file, content).map_err(|e| e.to_string())?;
    } else if desktop_file.exists() {
        std::fs::remove_file(&desktop_file).map_err(|e| e.to_string())?;
    }
    Ok(())
}
