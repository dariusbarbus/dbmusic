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
use std::env;
use std::path::PathBuf;

use crate::library::database;
use crate::library::scanner::{self, ScanEvent};

const APP_ID: &str = "com.dbmusic.App";

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    if let Some(scan_dir) = env::var_os("DBMUSIC_SCAN_DIR") {
        return run_headless_scan(PathBuf::from(scan_dir));
    }

    gst::init()?;

    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        let window = ui::window::build(app);
        window.present();
    });

    app.run();

    Ok(())
}

fn run_headless_scan(scan_dir: PathBuf) -> Result<()> {
    let db_path = env::var_os("DBMUSIC_SCAN_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("dbmusic-scan-debug.sqlite3"));

    println!("Scanning {}", scan_dir.display());
    println!("Writing SQLite cache to {}", db_path.display());

    let rx = scanner::spawn_scan(db_path.clone(), vec![scan_dir]);
    let mut final_seen = false;

    while let Ok(event) = rx.recv_blocking() {
        match event {
            ScanEvent::Progress { done, total } => {
                println!("Progress: {done}/{total}");
            }
            ScanEvent::FileError { path, reason } => {
                println!("FileError: {} => {}", path.display(), reason);
            }
            ScanEvent::Done(summary) => {
                println!(
                    "Done: total={}, processed={}, skipped={}, errors={}",
                    summary.total, summary.processed, summary.skipped, summary.errors
                );
                final_seen = true;
                break;
            }
        }
    }

    if final_seen {
        let conn = database::open(&db_path)?;
        let tracks = database::list_tracks(&conn)?;
        println!("Database now contains {} track(s)", tracks.len());
        for track in tracks {
            println!(
                "- {} | {} | {} | {}",
                track.title,
                track.path.display(),
                track.format,
                track.duration_ms
            );
        }
    }

    Ok(())
}
