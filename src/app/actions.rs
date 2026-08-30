use std::time::Duration;

use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;

use crate::app::state::SharedAppState;

pub fn register(app: &adw::Application, state: SharedAppState) {
    add_action(app, "play_pause", state.clone(), |state| {
        state.borrow_mut().play_pause();
    });
    add_action(app, "next", state.clone(), |state| {
        state.borrow_mut().next();
    });
    add_action(app, "prev", state.clone(), |state| {
        state.borrow_mut().previous();
    });
    add_action(app, "stop", state.clone(), |state| {
        state.borrow_mut().stop();
    });
    add_action(app, "seek_forward", state.clone(), |state| {
        state.borrow().seek_by(Duration::from_secs(10));
    });
    add_action(app, "volume_up", state.clone(), |state| {
        state.borrow_mut().adjust_volume(0.1);
    });
    add_action(app, "volume_down", state.clone(), |state| {
        state.borrow_mut().adjust_volume(-0.1);
    });
    add_action(app, "shuffle", state.clone(), |state| {
        state.borrow_mut().toggle_shuffle();
    });
    add_action(app, "repeat", state, |state| {
        state.borrow_mut().cycle_repeat();
    });

    let quit = gio::SimpleAction::new("quit", None);
    let app_weak = app.downgrade();
    quit.connect_activate(move |_, _| {
        if let Some(app) = app_weak.upgrade() {
            app.quit();
        }
    });
    app.add_action(&quit);

    app.set_accels_for_action("app.play_pause", &["space"]);
    app.set_accels_for_action("app.next", &["Right"]);
    app.set_accels_for_action("app.prev", &["Left"]);
    app.set_accels_for_action("app.quit", &["<Control>q"]);
}

fn add_action(
    app: &adw::Application,
    name: &str,
    state: SharedAppState,
    handler: impl Fn(&SharedAppState) + 'static,
) {
    let action = gio::SimpleAction::new(name, None);
    action.connect_activate(move |_, _| {
        handler(&state);
    });
    app.add_action(&action);
}
