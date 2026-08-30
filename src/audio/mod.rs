#![allow(dead_code)]

use std::time::Duration;

use thiserror::Error;

pub mod pipeline;
pub mod player;
pub mod queue;
pub mod replaygain;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
    Buffering,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerEvent {
    StateChanged(PlaybackState),
    PositionChanged(Duration),
    TrackEnded,
    Error(String),
}

#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("failed to create GStreamer element: {0}")]
    MissingElement(&'static str),
    #[error("failed to access GStreamer bus")]
    MissingBus,
    #[error("failed to watch GStreamer bus: {0}")]
    BusWatch(#[from] gstreamer::glib::BoolError),
    #[error("failed to set GStreamer state to {state:?}")]
    StateChange {
        state: gstreamer::State,
        #[source]
        source: gstreamer::StateChangeError,
    },
    #[error("failed to seek")]
    Seek(gstreamer::glib::BoolError),
    #[error("track path is not an absolute file path: {0}")]
    RelativeTrackPath(String),
}
