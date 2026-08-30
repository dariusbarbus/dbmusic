use async_channel::Sender;
use gst::prelude::*;
use gstreamer as gst;

use crate::audio::{PlaybackState, PlayerError, PlayerEvent};

pub struct Pipeline {
    playbin: gst::Element,
    _bus_watch: gst::bus::BusWatchGuard,
}

impl Pipeline {
    pub fn new(event_tx: Sender<PlayerEvent>) -> Result<Self, PlayerError> {
        let playbin = gst::ElementFactory::make("playbin3")
            .name("dbmusic-playbin")
            .build()
            .map_err(|_| PlayerError::MissingElement("playbin3"))?;
        let bus = playbin.bus().ok_or(PlayerError::MissingBus)?;
        let playbin_for_bus = playbin.clone();

        let bus_watch = bus.add_watch_local(move |_bus, message| {
            handle_bus_message(&playbin_for_bus, message, &event_tx);
            gst::glib::ControlFlow::Continue
        })?;

        set_state(&playbin, gst::State::Ready)?;

        Ok(Self {
            playbin,
            _bus_watch: bus_watch,
        })
    }

    pub fn element(&self) -> &gst::Element {
        &self.playbin
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
    }
}

pub fn set_state(element: &gst::Element, state: gst::State) -> Result<(), PlayerError> {
    element
        .set_state(state)
        .map(|_| ())
        .map_err(|source| PlayerError::StateChange { state, source })
}

fn handle_bus_message(
    playbin: &gst::Element,
    message: &gst::Message,
    event_tx: &Sender<PlayerEvent>,
) {
    use gst::MessageView;

    match message.view() {
        MessageView::Eos(_) => {
            let _ = event_tx.try_send(PlayerEvent::TrackEnded);
        }
        MessageView::Error(error) => {
            let message = match error.debug() {
                Some(debug) => format!("{} ({debug})", error.error()),
                None => error.error().to_string(),
            };
            let _ = event_tx.try_send(PlayerEvent::Error(message));
        }
        MessageView::StateChanged(state_changed) => {
            let is_own_state_change = message
                .src()
                .map(|source| source == &playbin.clone().upcast::<gst::Object>())
                .unwrap_or(false);

            if is_own_state_change {
                let state = match state_changed.current() {
                    gst::State::Playing => PlaybackState::Playing,
                    gst::State::Paused => PlaybackState::Paused,
                    gst::State::Ready | gst::State::Null => PlaybackState::Stopped,
                    _ => return,
                };
                let _ = event_tx.try_send(PlayerEvent::StateChanged(state));
            }
        }
        MessageView::Buffering(buffering) => {
            if buffering.percent() < 100 {
                let _ = event_tx.try_send(PlayerEvent::StateChanged(PlaybackState::Buffering));
            }
        }
        MessageView::Tag(_) => {}
        _ => {}
    }
}
