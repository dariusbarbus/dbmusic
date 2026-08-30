use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use tracing::{error, info};

use crate::audio::player::Player;
use crate::audio::queue::{Queue, RepeatMode};
use crate::audio::{PlaybackState, PlayerEvent};
use crate::config::Config;
use crate::library::database;
use crate::library::metadata;
use crate::library::scanner::{self, ScanEvent};
use crate::library::{Track, TrackId, TrackListItem};

pub type SharedAppState = Rc<RefCell<AppState>>;

pub struct AppState {
    player: Option<Player>,
    queue: Queue,
    library_tracks: Vec<TrackListItem>,
    current_state: PlaybackState,
    volume: f64,
    config: Config,
    db_worker: DbWorker,
    scan_rx: Option<Receiver<ScanEvent>>,
}

impl AppState {
    pub fn new(db_path: PathBuf) -> Result<(SharedAppState, Receiver<PlayerEvent>)> {
        let config = Config::load();
        let (player_tx, player_rx) = async_channel::unbounded();
        let player = match Player::new(player_tx) {
            Ok(player) => Some(player),
            Err(error) => {
                error!("failed to initialize player: {error}");
                None
            }
        };
        let db_worker = DbWorker::start(db_path);

        let state = Self {
            player,
            queue: Queue::default(),
            library_tracks: Vec::new(),
            current_state: PlaybackState::Stopped,
            volume: config.volume,
            config,
            db_worker,
            scan_rx: None,
        };

        Ok((Rc::new(RefCell::new(state)), player_rx))
    }

    pub fn load_debug_tracks(&mut self, paths: Vec<PathBuf>) {
        self.library_tracks = paths
            .into_iter()
            .enumerate()
            .filter_map(
                |(index, path)| match debug_track_from_path(index as i64 + 1, path) {
                    Ok(item) => Some(item),
                    Err(error) => {
                        error!("skipping debug track: {error}");
                        None
                    }
                },
            )
            .collect();

        self.queue.set_tracks(
            self.library_tracks
                .iter()
                .map(|item| item.track.id)
                .collect(),
        );
        info!("loaded {} debug track(s)", self.library_tracks.len());
    }

    pub fn refresh_library_blocking(&mut self) -> Result<()> {
        self.library_tracks = self.db_worker.list_track_items()?;
        info!("loaded {} library track(s)", self.library_tracks.len());
        Ok(())
    }

    pub fn start_configured_scan(&mut self) {
        if self.config.music_folders.is_empty() {
            return;
        }

        self.start_scan(self.config.music_folders.clone());
    }

    pub fn start_scan(&mut self, roots: Vec<PathBuf>) {
        let (scan_tx, scan_rx) = async_channel::unbounded();
        if let Err(error) = self.db_worker.scan_folders(roots, scan_tx) {
            error!("failed to start scan: {error}");
            return;
        }

        self.scan_rx = Some(scan_rx);
    }

    pub fn take_scan_rx(&mut self) -> Option<Receiver<ScanEvent>> {
        self.scan_rx.take()
    }

    pub fn has_library_tracks(&self) -> bool {
        !self.library_tracks.is_empty()
    }

    pub fn tracks_snapshot(&self) -> Vec<TrackListItem> {
        self.library_tracks.clone()
    }

    pub fn handle_player_event(&mut self, event: PlayerEvent) {
        match event {
            PlayerEvent::StateChanged(state) => {
                self.current_state = state;
                println!("PlayerEvent::StateChanged({state:?})");
            }
            PlayerEvent::PositionChanged(position) => {
                println!(
                    "PlayerEvent::PositionChanged({:.1}s)",
                    position.as_secs_f64()
                );
            }
            PlayerEvent::TrackEnded => {
                println!("PlayerEvent::TrackEnded");
                self.next();
            }
            PlayerEvent::Error(error) => {
                eprintln!("PlayerEvent::Error({error})");
            }
        }
    }

    pub fn play_pause(&mut self) {
        match self.current_state {
            PlaybackState::Playing | PlaybackState::Buffering => self.pause(),
            PlaybackState::Paused => self.play(),
            PlaybackState::Stopped => self.play_current_or_first(),
        }
    }

    pub fn play_current_or_first(&mut self) {
        if self.queue.current().is_none() {
            self.queue.set_tracks(
                self.library_tracks
                    .iter()
                    .map(|item| item.track.id)
                    .collect(),
            );
        }

        self.play_current();
    }

    pub fn play_track_at(&mut self, index: usize) {
        let Some(item) = self.library_tracks.get(index).cloned() else {
            return;
        };

        self.queue.set_tracks(
            self.library_tracks
                .iter()
                .map(|item| item.track.id)
                .collect(),
        );
        self.queue.play_now(item.track.id);
        self.play_current();
    }

    pub fn play_track_ids_from(&mut self, track_ids: Vec<TrackId>, selected: TrackId) {
        self.queue.set_tracks(track_ids);
        self.queue.play_now(selected);
        self.play_current();
    }

    pub fn play(&self) {
        if let Some(player) = self.player.as_ref() {
            player.play();
        }
    }

    pub fn pause(&self) {
        if let Some(player) = self.player.as_ref() {
            player.pause();
        }
    }

    pub fn stop(&mut self) {
        if let Some(player) = self.player.as_ref() {
            player.stop();
        }
        self.current_state = PlaybackState::Stopped;
    }

    pub fn next(&mut self) {
        if self.queue.current().is_none() && !self.library_tracks.is_empty() {
            self.queue.set_tracks(
                self.library_tracks
                    .iter()
                    .map(|item| item.track.id)
                    .collect(),
            );
        } else {
            self.queue.advance();
        }
        self.play_current();
    }

    pub fn previous(&mut self) {
        self.queue.previous();
        self.play_current();
    }

    pub fn seek_by(&self, delta: Duration) {
        let Some(player) = self.player.as_ref() else {
            return;
        };

        let next = player.position().unwrap_or_default().saturating_add(delta);
        if let Err(error) = player.seek(next) {
            error!("seek failed: {error}");
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(player) = self.player.as_ref() {
            player.set_volume(self.volume);
        }
        println!("Volume: {:.1}", self.volume);
    }

    pub fn adjust_volume(&mut self, delta: f64) {
        self.set_volume(self.volume + delta);
    }

    pub fn toggle_shuffle(&mut self) {
        let next = !self.queue.is_shuffle();
        self.queue.set_shuffle(next);
        println!("Shuffle: {next}; current={:?}", self.queue.current());
    }

    pub fn cycle_repeat(&mut self) {
        let next = match self.queue.repeat() {
            RepeatMode::Off => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Queue,
            RepeatMode::Queue => RepeatMode::Off,
        };
        self.queue.set_repeat(next);
        println!("Repeat: {next:?}");
    }

    fn play_current(&mut self) {
        let Some(track_id) = self.queue.current() else {
            println!("Queue ended");
            self.stop();
            return;
        };

        let Some(track) = self.find_track(track_id).cloned() else {
            error!("queue referenced missing track id {}", track_id.0);
            self.stop();
            return;
        };

        let Some(player) = self.player.as_mut() else {
            error!("player is unavailable");
            return;
        };

        println!("Now playing: {}", track.path.display());
        if let Err(error) = player.play_track(&track) {
            error!("play failed: {error}");
        }
    }

    fn find_track(&self, id: TrackId) -> Option<&Track> {
        self.library_tracks
            .iter()
            .find(|item| item.track.id == id)
            .map(|item| &item.track)
    }
}

#[derive(Debug, Clone)]
pub struct DbWorker {
    tx: Sender<DbRequest>,
}

impl DbWorker {
    pub fn start(db_path: PathBuf) -> Self {
        let (tx, rx) = async_channel::unbounded();

        thread::spawn(move || {
            let conn = match database::open(&db_path) {
                Ok(conn) => conn,
                Err(error) => {
                    error!("failed to open DB worker connection: {error}");
                    return;
                }
            };

            while let Ok(request) = rx.recv_blocking() {
                match request {
                    DbRequest::ScanFolders { roots, scan_tx } => {
                        if let Err(error) = scanner::scan_roots(&conn, roots, scan_tx.clone()) {
                            let _ = scan_tx.send_blocking(ScanEvent::FileError {
                                path: PathBuf::from("<db-worker>"),
                                reason: error.to_string(),
                            });
                        }
                    }
                    DbRequest::ListTrackItems { response_tx } => {
                        let result =
                            database::list_track_items(&conn).map_err(|error| error.to_string());
                        let _ = response_tx.send_blocking(result);
                    }
                    DbRequest::Shutdown => break,
                }
            }
        });

        Self { tx }
    }

    pub fn scan_folders(&self, roots: Vec<PathBuf>, scan_tx: Sender<ScanEvent>) -> Result<()> {
        self.tx
            .send_blocking(DbRequest::ScanFolders { roots, scan_tx })
            .context("failed to send scan request to DB worker")
    }

    pub fn list_track_items(&self) -> Result<Vec<TrackListItem>> {
        let (response_tx, response_rx) = async_channel::bounded(1);
        self.tx
            .send_blocking(DbRequest::ListTrackItems { response_tx })
            .context("failed to send list_track_items request to DB worker")?;
        response_rx
            .recv_blocking()
            .context("failed to receive list_track_items response from DB worker")?
            .map_err(anyhow::Error::msg)
    }
}

impl Drop for DbWorker {
    fn drop(&mut self) {
        let _ = self.tx.try_send(DbRequest::Shutdown);
    }
}

enum DbRequest {
    ScanFolders {
        roots: Vec<PathBuf>,
        scan_tx: Sender<ScanEvent>,
    },
    ListTrackItems {
        response_tx: Sender<Result<Vec<TrackListItem>, String>>,
    },
    Shutdown,
}

fn debug_track_from_path(id: i64, path: PathBuf) -> Result<TrackListItem> {
    let file_metadata = std::fs::metadata(&path)?;
    let tag_metadata = metadata::extract(&path)?;
    let file_size = i64::try_from(file_metadata.len()).unwrap_or(i64::MAX);
    let last_modified = file_metadata
        .modified()
        .ok()
        .and_then(|mtime| mtime.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        .unwrap_or_default();

    let folder_path = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let artist_name = Some(tag_metadata.artist.clone());
    let album_title = Some(tag_metadata.album.clone());

    Ok(TrackListItem {
        track: Track {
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
        },
        artist_name,
        album_title,
        folder_path,
    })
}

pub fn collect_debug_audio_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut tracks = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && is_supported_audio_file(&path) {
            tracks.push(std::fs::canonicalize(path)?);
        }
    }
    tracks.sort();
    Ok(tracks)
}

fn is_supported_audio_file(path: &Path) -> bool {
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
