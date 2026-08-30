use gtk4::prelude::*;
use gtk4::{self as gtk, Align, Orientation};
use libadwaita as adw;

use crate::app::state::SharedAppState;
use crate::ui::album_view;
use crate::ui::library_view::{self, LibraryModels};

pub fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let status_page = adw::StatusPage::builder()
        .title("dbmusic")
        .description("dbmusic - under construction")
        .icon_name("audio-x-generic-symbolic")
        .vexpand(true)
        .hexpand(true)
        .build();

    let content = gtk::Box::builder()
        .orientation(Orientation::Vertical)
        .valign(Align::Fill)
        .halign(Align::Fill)
        .vexpand(true)
        .hexpand(true)
        .build();
    content.append(&status_page);

    adw::ApplicationWindow::builder()
        .application(app)
        .title("dbmusic")
        .default_width(1000)
        .default_height(700)
        .content(&content)
        .build()
}

pub fn build_library(
    app: &adw::Application,
    state: SharedAppState,
) -> (adw::ApplicationWindow, LibraryModels) {
    let models = LibraryModels::new();
    models.refresh(&state.borrow().tracks_snapshot());

    let stack = adw::ViewStack::new();
    stack.set_vexpand(true);
    stack.set_hexpand(true);

    let songs = library_view::build_songs_view(state.clone(), &models);
    let albums = album_view::build_albums_view(state.clone(), &models);
    let artists = library_view::build_artists_view(&models);
    let folders = library_view::build_folders_view(&models);

    stack.add_titled(&songs, Some("songs"), "Songs");
    stack.add_titled(&albums, Some("albums"), "Albums");
    stack.add_titled(&artists, Some("artists"), "Artists");
    stack.add_titled(&folders, Some("folders"), "Folders");

    let switcher = adw::ViewSwitcher::builder()
        .stack(&stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();

    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&switcher));

    let content = gtk::Box::builder()
        .orientation(Orientation::Vertical)
        .vexpand(true)
        .hexpand(true)
        .build();
    content.append(&header);
    content.append(&stack);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("dbmusic")
        .default_width(1000)
        .default_height(700)
        .content(&content)
        .build();

    (window, models)
}
