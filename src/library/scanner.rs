use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use async_channel::Receiver;
use thiserror::Error;
use walkdir::WalkDir;

use crate::library::database;
use crate::library::metadata::{self, TrackMetadata};
use crate::library::{Track, TrackId};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanSummary {
    pub total: usize,
    pub processed: usize,
    pub skipped: usize,
    pub errors: usize,
}

#[derive(Debug, Clone)]
pub enum ScanEvent {
    Progress { done: usize, total: usize },
    FileError { path: PathBuf, reason: String },
    Done(ScanSummary),
}

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("failed to open database: {0}")]
    Database(#[from] anyhow::Error),
}

pub fn spawn_scan(db_path: PathBuf, roots: Vec<PathBuf>) -> Receiver<ScanEvent> {
    let (tx, rx) = async_channel::unbounded();

    thread::spawn(move || {
        let result = run_scan(db_path, roots, tx.clone());
        if let Err(error) = result {
            let _ = tx.send_blocking(ScanEvent::FileError {
                path: PathBuf::from("<scanner>"),
                reason: error.to_string(),
            });
            let _ = tx.send_blocking(ScanEvent::Done(ScanSummary {
                total: 0,
                processed: 0,
                skipped: 0,
                errors: 1,
            }));
        }
    });

    rx
}

fn run_scan(
    db_path: PathBuf,
    roots: Vec<PathBuf>,
    tx: async_channel::Sender<ScanEvent>,
) -> Result<(), ScanError> {
    let conn = database::open(&db_path)?;
    scan_roots(&conn, roots, tx)
}

pub fn scan_roots(
    conn: &rusqlite::Connection,
    roots: Vec<PathBuf>,
    tx: async_channel::Sender<ScanEvent>,
) -> Result<(), ScanError> {
    let candidate_files = collect_candidate_files(&roots);
    let total = candidate_files.len();
    let mut done = 0usize;
    let mut processed = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;

    for root in roots {
        let folder_id =
            database::get_or_create_folder(&conn, &root).map_err(ScanError::Database)?;
        let mut seen_paths = HashSet::new();

        for path in candidate_files
            .iter()
            .filter(|path| path.starts_with(&root))
            .cloned()
        {
            seen_paths.insert(path.clone());
            let metadata = fs::metadata(&path);
            let file_metadata = match metadata {
                Ok(file_metadata) => file_metadata,
                Err(error) => {
                    errors += 1;
                    done += 1;
                    let _ = tx.send_blocking(ScanEvent::FileError {
                        path: path.clone(),
                        reason: error.to_string(),
                    });
                    let _ = tx.send_blocking(ScanEvent::Progress { done, total });
                    continue;
                }
            };

            let file_size = i64::try_from(file_metadata.len()).unwrap_or(i64::MAX);
            let last_modified = file_metadata
                .modified()
                .ok()
                .and_then(|mtime| mtime.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|duration| i64::try_from(duration.as_secs()).ok())
                .unwrap_or_default();

            if let Some(existing) =
                database::track_file_state(&conn, &path).map_err(ScanError::Database)?
            {
                if existing.file_size == file_size && existing.last_modified == last_modified {
                    skipped += 1;
                    done += 1;
                    let _ = tx.send_blocking(ScanEvent::Progress { done, total });
                    continue;
                }
            }

            match metadata::extract(&path) {
                Ok(track_metadata) => {
                    let existing_id = database::track_file_state(&conn, &path)
                        .map_err(ScanError::Database)?
                        .map(|state| state.id)
                        .unwrap_or_else(|| database::next_track_id(&conn).unwrap_or(1));

                    let artist_id = database::get_or_create_artist(&conn, &track_metadata.artist)
                        .map_err(ScanError::Database)?;
                    let album_artist_id = match track_metadata
                        .album_artist
                        .as_deref()
                        .filter(|value| !value.trim().is_empty())
                    {
                        Some(album_artist) => Some(
                            database::get_or_create_artist(&conn, album_artist)
                                .map_err(ScanError::Database)?,
                        ),
                        None => Some(artist_id),
                    };
                    let album_id = database::get_or_create_album(
                        &conn,
                        &track_metadata.album,
                        album_artist_id,
                        track_metadata.year,
                        None,
                    )
                    .map_err(ScanError::Database)?;

                    let track = build_track(
                        existing_id,
                        folder_id,
                        &path,
                        file_size,
                        last_modified,
                        artist_id,
                        album_id,
                        track_metadata,
                    );

                    database::upsert_track(&conn, &track).map_err(ScanError::Database)?;
                    processed += 1;
                }
                Err(error) => {
                    errors += 1;
                    let _ = tx.send_blocking(ScanEvent::FileError {
                        path: path.clone(),
                        reason: error.to_string(),
                    });
                }
            }

            done += 1;
            let _ = tx.send_blocking(ScanEvent::Progress { done, total });
        }

        database::prune_missing(&conn, folder_id, &seen_paths).map_err(ScanError::Database)?;
    }

    let _ = tx.send_blocking(ScanEvent::Done(ScanSummary {
        total,
        processed,
        skipped,
        errors,
    }));

    Ok(())
}

fn collect_candidate_files(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();

    for root in roots {
        for entry in WalkDir::new(root).follow_links(false) {
            let Ok(entry) = entry else {
                continue;
            };

            if !entry.file_type().is_file() {
                continue;
            }

            let path = entry.path();
            if is_supported_audio_file(path) {
                files.push(path.to_path_buf());
            }
        }
    }

    files.sort();
    files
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

fn build_track(
    id: i64,
    folder_id: i64,
    path: &Path,
    file_size: i64,
    last_modified: i64,
    artist_id: i64,
    album_id: i64,
    metadata: TrackMetadata,
) -> Track {
    Track {
        id: TrackId(id),
        path: path.to_path_buf(),
        folder_id,
        title: metadata.title,
        artist_id: Some(artist_id),
        album_id: Some(album_id),
        genre: metadata.genre,
        year: metadata.year,
        track_number: metadata.track_number,
        disc_number: metadata.disc_number,
        composer: metadata.composer,
        duration_ms: metadata.duration_ms,
        format: metadata.format,
        file_size,
        replaygain_track_gain: metadata.replaygain_track_gain,
        replaygain_track_peak: metadata.replaygain_track_peak,
        replaygain_album_gain: metadata.replaygain_album_gain,
        replaygain_album_peak: metadata.replaygain_album_peak,
        artwork_id: None,
        last_modified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_audio_extension_filter_matches_spec() {
        assert!(is_supported_audio_file(Path::new("song.flac")));
        assert!(is_supported_audio_file(Path::new("song.oga")));
        assert!(is_supported_audio_file(Path::new("song.m4a")));
        assert!(!is_supported_audio_file(Path::new("cover.jpg")));
        assert!(!is_supported_audio_file(Path::new("README.txt")));
    }
}
