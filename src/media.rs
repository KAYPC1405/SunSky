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

#[cfg(target_os = "windows")]
mod platform {
    use super::MediaInfo;
    use std::sync::Mutex;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};

    type ThumbCache = (String, String, String, Option<Vec<u8>>);
    static THUMB_CACHE: Mutex<Option<ThumbCache>> = Mutex::new(None);

    fn current_session() -> Option<GlobalSystemMediaTransportControlsSession> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()?
            .join()
            .ok()?;
        manager.GetCurrentSession().ok()
    }

    fn read_thumbnail(
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<Vec<u8>> {
        let thumb_ref = props.Thumbnail().ok()?;
        let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 2 * 1024 * 1024 {
            return None;
        }
        let capacity = size as u32;
        let buffer = Buffer::Create(capacity).ok()?;
        stream
            .ReadAsync(&buffer, capacity, InputStreamOptions::ReadAhead)
            .ok()?
            .join()
            .ok()?;
        let data_len = buffer.Length().ok()? as usize;
        if data_len == 0 {
            return None;
        }
        let reader = DataReader::FromBuffer(&buffer).ok()?;
        let mut bytes = vec![0u8; data_len];
        reader.ReadBytes(&mut bytes).ok()?;
        Some(bytes)
    }

    pub fn get_current_media() -> MediaInfo {
        let Some(session) = current_session() else {
            return MediaInfo::default();
        };

        let source_app = session
            .SourceAppUserModelId()
            .map(|s| s.to_string())
            .unwrap_or_default();

        let playback_info = session.GetPlaybackInfo().ok();
        let is_playing = playback_info
            .as_ref()
            .and_then(|info| info.PlaybackStatus().ok())
            .map(|status| status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);

        let can_seek_flag = playback_info
            .as_ref()
            .and_then(|info| info.Controls().ok())
            .and_then(|ctrl| ctrl.IsPlaybackPositionEnabled().ok())
            .unwrap_or(false);

        let (position_ms, duration_ms) = session
            .GetTimelineProperties()
            .ok()
            .map(|tl| {
                let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0).max(0);
                let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0).max(0);
                let pos = tl.Position().map(|t| t.Duration).unwrap_or(0).max(0);
                let dur_ms = (end.saturating_sub(start) / 10_000) as u64;
                let pos_ms = (pos.saturating_sub(start) / 10_000) as u64;
                (pos_ms.min(dur_ms.max(pos_ms)), dur_ms)
            })
            .unwrap_or((0, 0));

        let can_seek = duration_ms > 0 && can_seek_flag;

        let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
            return MediaInfo {
                is_playing,
                source_app,
                has_media: true,
                position_ms,
                duration_ms,
                can_seek,
                ..Default::default()
            };
        };
        let Ok(props) = props_op.join() else {
            return MediaInfo {
                is_playing,
                source_app,
                has_media: true,
                position_ms,
                duration_ms,
                can_seek,
                ..Default::default()
            };
        };

        let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
        let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
        let album_title = props
            .AlbumTitle()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());

        let thumbnail_bytes = {
            let cached = THUMB_CACHE.lock().ok().and_then(|g| g.clone());
            if let Some((ct, ca, cs, thumb)) = cached {
                if ct == title && ca == artist && cs == source_app {
                    thumb
                } else {
                    let fresh = read_thumbnail(&props);
                    if let Ok(mut g) = THUMB_CACHE.lock() {
                        *g = Some((title.clone(), artist.clone(), source_app.clone(), fresh.clone()));
                    }
                    fresh
                }
            } else {
                let fresh = read_thumbnail(&props);
                if let Ok(mut g) = THUMB_CACHE.lock() {
                    *g = Some((title.clone(), artist.clone(), source_app.clone(), fresh.clone()));
                }
                fresh
            }
        };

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
        if let Some(session) = current_session() {
            let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.join());
        }
    }

    pub fn next() {
        if let Some(session) = current_session() {
            let _ = session.TrySkipNextAsync().and_then(|op| op.join());
        }
    }

    pub fn previous() {
        if let Some(session) = current_session() {
            let _ = session.TrySkipPreviousAsync().and_then(|op| op.join());
        }
    }

    pub fn seek(position_ms: u64) {
        if let Some(session) = current_session() {
            let ticks = (position_ms as i64).saturating_mul(10_000);
            let _ = session
                .TryChangePlaybackPositionAsync(ticks)
                .and_then(|op| op.join());
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    // MPRIS2 D-Bus stub prepared for Linux support
    use super::MediaInfo;
    pub fn get_current_media() -> MediaInfo {
        MediaInfo::default()
    }
    pub fn play_pause() {}
    pub fn next() {}
    pub fn previous() {}
    pub fn seek(_position_ms: u64) {}
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod platform {
    use super::MediaInfo;
    pub fn get_current_media() -> MediaInfo {
        MediaInfo::default()
    }
    pub fn play_pause() {}
    pub fn next() {}
    pub fn previous() {}
    pub fn seek(_position_ms: u64) {}
}

pub use platform::{get_current_media, next, play_pause, previous, seek};
