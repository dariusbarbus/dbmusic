mod app;
mod audio;
mod config;
mod library;
mod mpris;
mod ui;

use anyhow::Result;
use async_channel::Receiver;
use gstreamer as gst;
use gtk4::prelude::*;
use gtk4::{Align, Orientation};
use libadwaita as adw;
use std::cell::RefCell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use crate::audio::player::Player;
use crate::audio::queue::{Queue, RepeatMode};
use crate::audio::PlayerEvent;
use crate::library::database;
use crate::library::metadata;
use crate::library::scanner::{self, ScanEvent};
use crate::library::{Track, TrackId};

const APP_ID: &str = "com.dbmusic.App";

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    if let Some(scan_dir) = env::var_os("DBMUSIC_SCAN_DIR") {
        return run_headless_scan(PathBuf::from(scan_dir));
    }

    gst::init()?;

    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        let window = match debug_track_paths() {
            Ok(Some(track_paths)) => build_debug_player_window(app, track_paths),
            Ok(None) => ui::window::build(app),
            Err(error) => {
                eprintln!("Failed to prepare debug tracks: {error}");
                ui::window::build(app)
            }
        };
        window.present();
    });

    app.run();

    Ok(())
}

fn build_debug_player_window(
    app: &adw::Application,
    track_paths: Vec<PathBuf>,
) -> adw::ApplicationWindow {
    let (event_tx, event_rx) = async_channel::unbounded();
    let player = match Player::new(event_tx) {
        Ok(player) => Some(Rc::new(RefCell::new(player))),
        Err(error) => {
            eprintln!("Failed to initialize player: {error}");
            None
        }
    };
    let tracks = Rc::new(debug_tracks_from_paths(track_paths));
    let queue = Rc::new(RefCell::new(Queue::default()));

    drain_player_events(event_rx, player.clone(), queue.clone(), tracks.clone());

    let content = gtk4::Box::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .valign(Align::Center)
        .halign(Align::Center)
        .build();

    let status_page = adw::StatusPage::builder()
        .title("dbmusic")
        .description("Milestone 4 debug queue player")
        .icon_name("audio-x-generic-symbolic")
        .build();
    content.append(&status_page);

    let controls = gtk4::Box::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::Center)
        .build();

    let play = gtk4::Button::with_label("Play Track");
    let pause = gtk4::Button::with_label("Pause");
    let resume = gtk4::Button::with_label("Resume");
    let stop = gtk4::Button::with_label("Stop");
    let previous = gtk4::Button::with_label("Previous");
    let next = gtk4::Button::with_label("Next");
    let seek = gtk4::Button::with_label("+10s");
    let quieter = gtk4::Button::with_label("Vol -");
    let louder = gtk4::Button::with_label("Vol +");
    let shuffle = gtk4::Button::with_label("Shuffle");
    let repeat = gtk4::Button::with_label("Repeat");

    for button in [
        &play, &pause, &resume, &stop, &previous, &next, &seek, &quieter, &louder, &shuffle,
        &repeat,
    ] {
        controls.append(button);
    }
    content.append(&controls);

    let volume = Rc::new(RefCell::new(0.8));

    if let Some(player) = player.clone() {
        let queue = queue.clone();
        let tracks = tracks.clone();
        play.connect_clicked(move |_| {
            if tracks.is_empty() {
                eprintln!("No debug tracks loaded");
                return;
            }

            queue
                .borrow_mut()
                .set_tracks(tracks.iter().map(|track| track.id).collect());
            if let Some(track) = queue
                .borrow()
                .current()
                .and_then(|id| find_track(&tracks, id))
            {
                println!("Now playing: {}", track.path.display());
                if let Err(error) = player.borrow_mut().play_track(track) {
                    eprintln!("Play failed: {error}");
                }
            }
        });
    }

    if let Some(player) = player.clone() {
        pause.connect_clicked(move |_| player.borrow().pause());
    }

    if let Some(player) = player.clone() {
        resume.connect_clicked(move |_| player.borrow().play());
    }

    if let Some(player) = player.clone() {
        stop.connect_clicked(move |_| player.borrow().stop());
    }

    if let Some(player) = player.clone() {
        let queue = queue.clone();
        let tracks = tracks.clone();
        previous.connect_clicked(move |_| {
            play_queue_track(&player, &queue, &tracks, Queue::previous);
        });
    }

    if let Some(player) = player.clone() {
        let queue = queue.clone();
        let tracks = tracks.clone();
        next.connect_clicked(move |_| {
            play_queue_track(&player, &queue, &tracks, Queue::advance);
        });
    }

    if let Some(player) = player.clone() {
        seek.connect_clicked(move |_| {
            let next = player
                .borrow()
                .position()
                .unwrap_or_default()
                .saturating_add(Duration::from_secs(10));
            if let Err(error) = player.borrow().seek(next) {
                eprintln!("Seek failed: {error}");
            }
        });
    }

    if let Some(player) = player.clone() {
        let volume = volume.clone();
        quieter.connect_clicked(move |_| {
            let mut value = volume.borrow_mut();
            *value = (*value - 0.1_f64).clamp(0.0, 1.0);
            player.borrow().set_volume(*value);
            println!("Volume: {:.1}", *value);
        });
    }

    if let Some(player) = player {
        louder.connect_clicked(move |_| {
            let mut value = volume.borrow_mut();
            *value = (*value + 0.1_f64).clamp(0.0, 1.0);
            player.borrow().set_volume(*value);
            println!("Volume: {:.1}", *value);
        });
    }

    {
        let queue = queue.clone();
        shuffle.connect_clicked(move |_| {
            let mut queue = queue.borrow_mut();
            let next = !queue.is_shuffle();
            queue.set_shuffle(next);
            println!("Shuffle: {next}; current={:?}", queue.current());
        });
    }

    {
        let queue = queue.clone();
        repeat.connect_clicked(move |_| {
            let mut queue = queue.borrow_mut();
            let next = match queue.repeat() {
                RepeatMode::Off => RepeatMode::Track,
                RepeatMode::Track => RepeatMode::Queue,
                RepeatMode::Queue => RepeatMode::Off,
            };
            queue.set_repeat(next);
            println!("Repeat: {next:?}");
        });
    }

    adw::ApplicationWindow::builder()
        .application(app)
        .title("dbmusic")
        .default_width(1000)
        .default_height(700)
        .content(&content)
        .build()
}

fn drain_player_events(
    event_rx: Receiver<PlayerEvent>,
    player: Option<Rc<RefCell<Player>>>,
    queue: Rc<RefCell<Queue>>,
    tracks: Rc<Vec<Track>>,
) {
    gtk4::glib::spawn_future_local(async move {
        while let Ok(event) = event_rx.recv().await {
            match event {
                PlayerEvent::StateChanged(state) => {
                    println!("PlayerEvent::StateChanged({state:?})")
                }
                PlayerEvent::PositionChanged(position) => {
                    println!(
                        "PlayerEvent::PositionChanged({:.1}s)",
                        position.as_secs_f64()
                    );
                }
                PlayerEvent::TrackEnded => println!("PlayerEvent::TrackEnded"),
                PlayerEvent::Error(ref error) => eprintln!("PlayerEvent::Error({error})"),
            }

            if event == PlayerEvent::TrackEnded {
                if let Some(player) = player.as_ref() {
                    play_queue_track(player, &queue, &tracks, Queue::advance);
                }
            }
        }
    });
}

fn play_queue_track(
    player: &Rc<RefCell<Player>>,
    queue: &Rc<RefCell<Queue>>,
    tracks: &Rc<Vec<Track>>,
    navigation: fn(&mut Queue) -> Option<TrackId>,
) {
    let next = {
        let mut queue = queue.borrow_mut();
        navigation(&mut queue)
    };

    match next.and_then(|id| find_track(tracks, id)) {
        Some(track) => {
            println!("Now playing: {}", track.path.display());
            if let Err(error) = player.borrow_mut().play_track(track) {
                eprintln!("Play failed: {error}");
            }
        }
        None => {
            println!("Queue ended");
            player.borrow().stop();
        }
    }
}

fn find_track(tracks: &[Track], id: TrackId) -> Option<&Track> {
    tracks.iter().find(|track| track.id == id)
}

fn debug_track_paths() -> Result<Option<Vec<PathBuf>>> {
    if let Some(queue_dir) = env::var_os("DBMUSIC_DEBUG_QUEUE_DIR") {
        let mut tracks = Vec::new();
        for entry in fs::read_dir(queue_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() && is_debug_audio_file(&path) {
                tracks.push(fs::canonicalize(path)?);
            }
        }
        tracks.sort();
        return Ok(Some(tracks));
    }

    Ok(env::var_os("DBMUSIC_DEBUG_TRACK")
        .map(PathBuf::from)
        .map(fs::canonicalize)
        .transpose()?
        .map(|path| vec![path]))
}

fn debug_tracks_from_paths(paths: Vec<PathBuf>) -> Vec<Track> {
    paths
        .into_iter()
        .enumerate()
        .filter_map(
            |(index, path)| match debug_track_from_path(index as i64 + 1, path) {
                Ok(track) => Some(track),
                Err(error) => {
                    eprintln!("Skipping debug track: {error}");
                    None
                }
            },
        )
        .collect()
}

fn debug_track_from_path(id: i64, path: PathBuf) -> Result<Track> {
    let file_metadata = fs::metadata(&path)?;
    let tag_metadata = metadata::extract(&path)?;
    let file_size = i64::try_from(file_metadata.len()).unwrap_or(i64::MAX);
    let last_modified = file_metadata
        .modified()
        .ok()
        .and_then(|mtime| mtime.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        .unwrap_or_default();

    Ok(Track {
        id: TrackId(id),
        path,
        folder_id: 1,
        title: tag_metadata.title,
        artist_id: None,
        album_id: None,
        genre: tag_metadata.genre,
        year: tag_metadata.year,
        track_number: tag_metadata.track_number,
        disc_number: tag_metadata.disc_number,
        composer: tag_metadata.composer,
        duration_ms: tag_metadata.duration_ms,
        format: tag_metadata.format,
        file_size,
        replaygain_track_gain: tag_metadata.replaygain_track_gain,
        replaygain_track_peak: tag_metadata.replaygain_track_peak,
        replaygain_album_gain: tag_metadata.replaygain_album_gain,
        replaygain_album_peak: tag_metadata.replaygain_album_peak,
        artwork_id: None,
        last_modified,
    })
}

fn is_debug_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .map(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "flac" | "mp3" | "wav" | "ogg" | "oga" | "opus" | "m4a" | "aac"
            )
        })
        .unwrap_or(false)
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
