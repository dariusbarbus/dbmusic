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

use crate::app::state::{collect_debug_audio_files, AppState, SharedAppState};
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
        let db_path = env::var_os("DBMUSIC_APP_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("dbmusic-app-debug.sqlite3"));
        let (state, player_rx) = match AppState::new(db_path) {
            Ok(parts) => parts,
            Err(error) => {
                eprintln!("Failed to initialize app state: {error}");
                return;
            }
        };

        app::actions::register(app, state.clone());
        drain_app_player_events(state.clone(), player_rx);

        if let Err(error) = state.borrow_mut().refresh_library_blocking() {
            eprintln!("Failed to load library from DB: {error}");
        }

        let mut scan_rx = None;
        let force_library_window = env::var_os("DBMUSIC_APP_SCAN_DIR").is_some();

        if let Some(track_paths) = debug_track_paths() {
            state.borrow_mut().load_debug_tracks(track_paths);
        } else if let Some(scan_dir) = env::var_os("DBMUSIC_APP_SCAN_DIR") {
            state.borrow_mut().start_scan(vec![PathBuf::from(scan_dir)]);
            scan_rx = state.borrow_mut().take_scan_rx();
        } else {
            state.borrow_mut().start_configured_scan();
            scan_rx = state.borrow_mut().take_scan_rx();
        }

        let window = if state.borrow().has_library_tracks() || force_library_window {
            let (window, models) = ui::window::build_library(app, state.clone());
            if let Some(scan_rx) = scan_rx {
                drain_scan_events(state.clone(), scan_rx, Some(models));
            }
            window
        } else {
            if let Some(scan_rx) = scan_rx {
                drain_scan_events(state.clone(), scan_rx, None);
            }
            ui::window::build(app)
        };
        window.present();
    });

    app.run();

    Ok(())
}

fn drain_app_player_events(
    state: SharedAppState,
    event_rx: async_channel::Receiver<audio::PlayerEvent>,
) {
    gtk4::glib::spawn_future_local(async move {
        while let Ok(event) = event_rx.recv().await {
            state.borrow_mut().handle_player_event(event);
        }
    });
}

fn drain_scan_events(
    state: SharedAppState,
    event_rx: async_channel::Receiver<ScanEvent>,
    models: Option<ui::library_view::LibraryModels>,
) {
    gtk4::glib::spawn_future_local(async move {
        while let Ok(event) = event_rx.recv().await {
            match event {
                ScanEvent::Progress { done, total } => println!("Scan progress: {done}/{total}"),
                ScanEvent::FileError { path, reason } => {
                    eprintln!("Scan file error: {} => {reason}", path.display());
                }
                ScanEvent::Done(summary) => {
                    println!(
                        "Scan done: total={}, processed={}, skipped={}, errors={}",
                        summary.total, summary.processed, summary.skipped, summary.errors
                    );
                    if let Err(error) = state.borrow_mut().refresh_library_blocking() {
                        eprintln!("Failed to refresh library after scan: {error}");
                    } else if let Some(models) = models.as_ref() {
                        models.refresh(&state.borrow().tracks_snapshot());
                    }
                    break;
                }
            }
        }
    });
}

fn debug_track_paths() -> Option<Vec<PathBuf>> {
    if let Some(queue_dir) = env::var_os("DBMUSIC_DEBUG_QUEUE_DIR") {
        return match collect_debug_audio_files(&PathBuf::from(queue_dir)) {
            Ok(paths) => Some(paths),
            Err(error) => {
                eprintln!("Failed to collect debug queue tracks: {error}");
                None
            }
        };
    }

    env::var_os("DBMUSIC_DEBUG_TRACK")
        .map(PathBuf::from)
        .map(|path| match path.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                eprintln!("Failed to canonicalize debug track: {error}");
                path
            }
        })
        .map(|path| vec![path])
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
