use gtk4::prelude::*;
use gtk4::{Align, Orientation};
use libadwaita as adw;

pub fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let status_page = adw::StatusPage::builder()
        .title("dbmusic")
        .description("dbmusic - under construction")
        .icon_name("audio-x-generic-symbolic")
        .vexpand(true)
        .hexpand(true)
        .build();

    let content = gtk4::Box::builder()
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
