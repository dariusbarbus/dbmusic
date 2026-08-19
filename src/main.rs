mod app;
mod audio;
mod config;
mod library;
mod mpris;
mod ui;

use anyhow::Result;
use gstreamer as gst;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

const APP_ID: &str = "com.dbmusic.App";

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    gst::init()?;
    adw::init()?;

    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        let window = ui::window::build(app);
        window.present();
    });

    app.run();

    Ok(())
}
