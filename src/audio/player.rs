use std::time::Duration;

use async_channel::Sender;
use gst::prelude::*;
use gstreamer as gst;

use crate::audio::pipeline::{set_state, Pipeline};
use crate::audio::{PlayerError, PlayerEvent};
use crate::config::ReplayGainMode;
use crate::library::Track;

pub struct Player {
    pipeline: Pipeline,
    event_tx: Sender<PlayerEvent>,
}

impl Player {
    pub fn new(event_tx: Sender<PlayerEvent>) -> Result<Self, PlayerError> {
        let pipeline = Pipeline::new(event_tx.clone())?;
        install_position_poller(pipeline.element().clone(), event_tx.clone());

        Ok(Self { pipeline, event_tx })
    }

    pub fn play_track(&mut self, track: &Track) -> Result<(), PlayerError> {
        let uri = track_uri(track)?;
        set_state(self.pipeline.element(), gst::State::Ready)?;
        self.pipeline.element().set_property("uri", &uri);
        set_state(self.pipeline.element(), gst::State::Playing)
    }

    pub fn play(&self) {
        if let Err(error) = set_state(self.pipeline.element(), gst::State::Playing) {
            let _ = self
                .event_tx
                .try_send(PlayerEvent::Error(error.to_string()));
        }
    }

    pub fn pause(&self) {
        if let Err(error) = set_state(self.pipeline.element(), gst::State::Paused) {
            let _ = self
                .event_tx
                .try_send(PlayerEvent::Error(error.to_string()));
        }
    }

    pub fn stop(&self) {
        if let Err(error) = set_state(self.pipeline.element(), gst::State::Ready) {
            let _ = self
                .event_tx
                .try_send(PlayerEvent::Error(error.to_string()));
        }
    }

    pub fn seek(&self, position: Duration) -> Result<(), PlayerError> {
        self.pipeline
            .element()
            .seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                duration_to_clock_time(position),
            )
            .map_err(PlayerError::Seek)?;
        Ok(())
    }

    pub fn set_volume(&self, linear: f64) {
        self.pipeline
            .element()
            .set_property("volume", linear.clamp(0.0, 1.0));
    }

    pub fn position(&self) -> Option<Duration> {
        self.pipeline
            .element()
            .query_position::<gst::ClockTime>()
            .map(clock_time_to_duration)
    }

    pub fn duration(&self) -> Option<Duration> {
        self.pipeline
            .element()
            .query_duration::<gst::ClockTime>()
            .map(clock_time_to_duration)
    }

    pub fn set_replaygain(&self, _mode: ReplayGainMode, _track: &Track) {
        // Milestone 10 applies ReplayGain. This method exists now to match the public API.
    }
}

fn install_position_poller(playbin: gst::Element, event_tx: Sender<PlayerEvent>) {
    gst::glib::timeout_add_local(Duration::from_millis(250), move || {
        let state = playbin.current_state();
        if state == gst::State::Playing {
            if let Some(position) = playbin.query_position::<gst::ClockTime>() {
                let _ = event_tx.try_send(PlayerEvent::PositionChanged(clock_time_to_duration(
                    position,
                )));
            }
        }

        gst::glib::ControlFlow::Continue
    });
}

fn track_uri(track: &Track) -> Result<String, PlayerError> {
    if !track.path.is_absolute() {
        return Err(PlayerError::RelativeTrackPath(
            track.path.to_string_lossy().into_owned(),
        ));
    }

    Ok(format!("file://{}", percent_encode_path(&track.path)))
}

fn percent_encode_path(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .bytes()
        .flat_map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                vec![byte as char]
            }
            _ => format!("%{byte:02X}").chars().collect(),
        })
        .collect()
}

fn duration_to_clock_time(duration: Duration) -> gst::ClockTime {
    gst::ClockTime::from_nseconds(duration.as_nanos().min(u64::MAX as u128) as u64)
}

fn clock_time_to_duration(clock_time: gst::ClockTime) -> Duration {
    Duration::from_nanos(clock_time.nseconds())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::TrackId;
    use std::path::PathBuf;

    #[test]
    fn absolute_paths_are_encoded_as_file_uris() {
        let track = track_at("/tmp/music/a song.mp3");
        assert_eq!(
            track_uri(&track).expect("absolute path should convert"),
            "file:///tmp/music/a%20song.mp3"
        );
    }

    #[test]
    fn relative_paths_are_rejected() {
        let track = track_at("music/song.mp3");
        assert!(matches!(
            track_uri(&track),
            Err(PlayerError::RelativeTrackPath(_))
        ));
    }

    fn track_at(path: &str) -> Track {
        Track {
            id: TrackId(1),
            path: PathBuf::from(path),
            folder_id: 1,
            title: "Song".to_string(),
            artist_id: None,
            album_id: None,
            genre: None,
            year: None,
            track_number: None,
            disc_number: None,
            composer: None,
            duration_ms: 1000,
            format: "mp3".to_string(),
            file_size: 1,
            replaygain_track_gain: None,
            replaygain_track_peak: None,
            replaygain_album_gain: None,
            replaygain_album_peak: None,
            artwork_id: None,
            last_modified: 1,
        }
    }
}
