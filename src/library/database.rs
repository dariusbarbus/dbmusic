use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::library::{Album, Artist, Track, TrackId, TrackListItem};

const SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackFileState {
    pub id: i64,
    pub file_size: i64,
    pub last_modified: i64,
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create database directory {}", parent.display()))?;
    }

    let conn = Connection::open(path)
        .with_context(|| format!("failed to open SQLite database at {}", path.display()))?;
    initialize(&conn)?;
    Ok(conn)
}

pub fn initialize(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .context("failed to enable foreign keys")?;

    let user_version: i32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .context("failed to read schema version")?;

    if user_version < SCHEMA_VERSION {
        create_schema(conn)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)
            .context("failed to update schema version")?;
    } else {
        create_schema(conn)?;
    }

    Ok(())
}

pub fn get_or_create_artist(conn: &Connection, name: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO artists (name) VALUES (?1)
         ON CONFLICT(name) DO NOTHING",
        params![name],
    )
    .context("failed to upsert artist")?;

    conn.query_row(
        "SELECT id FROM artists WHERE name = ?1",
        params![name],
        |row| row.get(0),
    )
    .context("failed to fetch artist id")
}

pub fn get_or_create_folder(conn: &Connection, path: &Path) -> Result<i64> {
    let path = path_to_string(path);

    conn.execute(
        "INSERT INTO folders (path) VALUES (?1)
         ON CONFLICT(path) DO NOTHING",
        params![path],
    )
    .context("failed to upsert folder")?;

    conn.query_row(
        "SELECT id FROM folders WHERE path = ?1",
        params![path],
        |row| row.get(0),
    )
    .context("failed to fetch folder id")
}

pub fn get_or_create_album(
    conn: &Connection,
    title: &str,
    album_artist_id: Option<i64>,
    year: Option<i32>,
    artwork_id: Option<i64>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO albums (title, album_artist_id, year, artwork_id)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(title, album_artist_id) DO UPDATE SET
             year = excluded.year,
             artwork_id = excluded.artwork_id",
        params![title, album_artist_id, year, artwork_id],
    )
    .context("failed to upsert album")?;

    conn.query_row(
        "SELECT id FROM albums
         WHERE title = ?1
           AND album_artist_id IS ?2",
        params![title, album_artist_id],
        |row| row.get(0),
    )
    .context("failed to fetch album id")
}

pub fn upsert_artwork(
    conn: &Connection,
    source_path: Option<&Path>,
    thumb_path: &Path,
) -> Result<i64> {
    let source_path = source_path.map(path_to_string);
    let thumb_path = path_to_string(thumb_path);

    conn.execute(
        "INSERT INTO artwork (source_path, thumb_path)
         VALUES (?1, ?2)
         ON CONFLICT(thumb_path) DO UPDATE SET source_path = excluded.source_path",
        params![source_path, thumb_path],
    )
    .context("failed to upsert artwork")?;

    conn.query_row(
        "SELECT id FROM artwork WHERE thumb_path = ?1",
        params![thumb_path],
        |row| row.get(0),
    )
    .context("failed to fetch artwork id")
}

pub fn upsert_track(conn: &Connection, track: &Track) -> Result<()> {
    conn.execute(
        "INSERT INTO tracks (
            id, path, folder_id, title, artist_id, album_id, genre, year, track_number,
            disc_number, composer, duration_ms, format, file_size,
            replaygain_track_gain, replaygain_track_peak,
            replaygain_album_gain, replaygain_album_peak,
            artwork_id, last_modified
        )
        VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
            ?10, ?11, ?12, ?13, ?14,
            ?15, ?16, ?17, ?18, ?19, ?20
        )
        ON CONFLICT(path) DO UPDATE SET
            folder_id = excluded.folder_id,
            title = excluded.title,
            artist_id = excluded.artist_id,
            album_id = excluded.album_id,
            genre = excluded.genre,
            year = excluded.year,
            track_number = excluded.track_number,
            disc_number = excluded.disc_number,
            composer = excluded.composer,
            duration_ms = excluded.duration_ms,
            format = excluded.format,
            file_size = excluded.file_size,
            replaygain_track_gain = excluded.replaygain_track_gain,
            replaygain_track_peak = excluded.replaygain_track_peak,
            replaygain_album_gain = excluded.replaygain_album_gain,
            replaygain_album_peak = excluded.replaygain_album_peak,
            artwork_id = excluded.artwork_id,
            last_modified = excluded.last_modified",
        params![
            track.id.0,
            path_to_string(&track.path),
            track.folder_id,
            track.title,
            track.artist_id,
            track.album_id,
            track.genre,
            track.year,
            track.track_number,
            track.disc_number,
            track.composer,
            track.duration_ms,
            track.format,
            track.file_size,
            track.replaygain_track_gain,
            track.replaygain_track_peak,
            track.replaygain_album_gain,
            track.replaygain_album_peak,
            track.artwork_id,
            track.last_modified,
        ],
    )
    .context("failed to upsert track")?;

    sync_track_fts(conn, track.id.0)?;
    Ok(())
}

pub fn track_file_state(conn: &Connection, path: &Path) -> Result<Option<TrackFileState>> {
    conn.query_row(
        "SELECT id, file_size, last_modified
         FROM tracks
         WHERE path = ?1",
        params![path_to_string(path)],
        |row| {
            Ok(TrackFileState {
                id: row.get(0)?,
                file_size: row.get(1)?,
                last_modified: row.get(2)?,
            })
        },
    )
    .optional()
    .context("failed to fetch track file state")
}

pub fn next_track_id(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COALESCE(MAX(id), 0) + 1 FROM tracks", [], |row| {
        row.get(0)
    })
    .context("failed to compute next track id")
}

pub fn list_tracks(conn: &Connection) -> Result<Vec<Track>> {
    let mut statement = conn
        .prepare(
            "SELECT id, path, folder_id, title, artist_id, album_id, genre, year,
                    track_number, disc_number, composer, duration_ms, format, file_size,
                    replaygain_track_gain, replaygain_track_peak,
                    replaygain_album_gain, replaygain_album_peak,
                    artwork_id, last_modified
             FROM tracks
             ORDER BY title COLLATE NOCASE, id",
        )
        .context("failed to prepare list_tracks statement")?;

    let rows = statement
        .query_map([], map_track_row)
        .context("failed to query tracks")?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect track rows")
}

pub fn list_track_items(conn: &Connection) -> Result<Vec<TrackListItem>> {
    let mut statement = conn
        .prepare(
            "SELECT
                t.id, t.path, t.folder_id, t.title, t.artist_id, t.album_id, t.genre, t.year,
                t.track_number, t.disc_number, t.composer, t.duration_ms, t.format, t.file_size,
                t.replaygain_track_gain, t.replaygain_track_peak,
                t.replaygain_album_gain, t.replaygain_album_peak,
                t.artwork_id, t.last_modified,
                ar.name,
                al.title,
                f.path
             FROM tracks t
             LEFT JOIN artists ar ON ar.id = t.artist_id
             LEFT JOIN albums al ON al.id = t.album_id
             JOIN folders f ON f.id = t.folder_id
             ORDER BY t.title COLLATE NOCASE, t.id",
        )
        .context("failed to prepare list_track_items statement")?;

    let rows = statement
        .query_map([], |row| {
            Ok(TrackListItem {
                track: map_track_row(row)?,
                artist_name: row.get(20)?,
                album_title: row.get(21)?,
                folder_path: PathBuf::from(row.get::<_, String>(22)?),
            })
        })
        .context("failed to query track items")?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect track item rows")
}

pub fn list_albums(conn: &Connection) -> Result<Vec<Album>> {
    let mut statement = conn
        .prepare(
            "SELECT id, title, album_artist_id, year, artwork_id
             FROM albums
             ORDER BY title COLLATE NOCASE, id",
        )
        .context("failed to prepare list_albums statement")?;

    let rows = statement
        .query_map([], |row| {
            Ok(Album {
                id: row.get(0)?,
                title: row.get(1)?,
                album_artist_id: row.get(2)?,
                year: row.get(3)?,
                artwork_id: row.get(4)?,
            })
        })
        .context("failed to query albums")?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect album rows")
}

pub fn list_artists(conn: &Connection) -> Result<Vec<Artist>> {
    let mut statement = conn
        .prepare("SELECT id, name FROM artists ORDER BY name COLLATE NOCASE, id")
        .context("failed to prepare list_artists statement")?;

    let rows = statement
        .query_map([], |row| {
            Ok(Artist {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })
        .context("failed to query artists")?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect artist rows")
}

pub fn tracks_for_album(conn: &Connection, album_id: i64) -> Result<Vec<Track>> {
    let mut statement = conn
        .prepare(
            "SELECT id, path, folder_id, title, artist_id, album_id, genre, year,
                    track_number, disc_number, composer, duration_ms, format, file_size,
                    replaygain_track_gain, replaygain_track_peak,
                    replaygain_album_gain, replaygain_album_peak,
                    artwork_id, last_modified
             FROM tracks
             WHERE album_id = ?1
             ORDER BY disc_number ASC NULLS FIRST, track_number ASC NULLS FIRST, id",
        )
        .context("failed to prepare tracks_for_album statement")?;

    let rows = statement
        .query_map(params![album_id], map_track_row)
        .context("failed to query tracks for album")?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect album track rows")
}

pub fn search(conn: &Connection, query: &str) -> Result<Vec<Track>> {
    let needle = query.trim();
    if needle.is_empty() {
        return Ok(Vec::new());
    }

    let fts_query = build_fts_query(needle);
    let like_query = format!("%{}%", needle.to_lowercase());

    let mut statement = conn
        .prepare(
            "SELECT DISTINCT
                t.id, t.path, t.folder_id, t.title, t.artist_id, t.album_id, t.genre, t.year,
                t.track_number, t.disc_number, t.composer, t.duration_ms, t.format, t.file_size,
                t.replaygain_track_gain, t.replaygain_track_peak,
                t.replaygain_album_gain, t.replaygain_album_peak,
                t.artwork_id, t.last_modified
             FROM tracks t
             LEFT JOIN artists ar ON ar.id = t.artist_id
             LEFT JOIN albums al ON al.id = t.album_id
             WHERE t.id IN (
                 SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?1
             )
             OR lower(t.title) LIKE ?2
             OR lower(COALESCE(ar.name, '')) LIKE ?2
             OR lower(COALESCE(al.title, '')) LIKE ?2
             OR lower(COALESCE(t.genre, '')) LIKE ?2
             ORDER BY t.title COLLATE NOCASE, t.id",
        )
        .context("failed to prepare search statement")?;

    let rows = statement
        .query_map(params![fts_query, like_query], map_track_row)
        .context("failed to execute search query")?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect search rows")
}

pub fn delete_track_by_path(conn: &Connection, path: &Path) -> Result<()> {
    let track_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM tracks WHERE path = ?1",
            params![path_to_string(path)],
            |row| row.get(0),
        )
        .optional()
        .context("failed to look up track by path before delete")?;

    if let Some(track_id) = track_id {
        conn.execute("DELETE FROM tracks_fts WHERE rowid = ?1", params![track_id])
            .context("failed to delete track FTS row")?;
    }

    conn.execute(
        "DELETE FROM tracks WHERE path = ?1",
        params![path_to_string(path)],
    )
    .context("failed to delete track row")?;

    Ok(())
}

pub fn prune_missing(
    conn: &Connection,
    folder_id: i64,
    seen_paths: &HashSet<PathBuf>,
) -> Result<()> {
    let mut statement = conn
        .prepare("SELECT path FROM tracks WHERE folder_id = ?1")
        .context("failed to prepare prune_missing statement")?;

    let existing_paths = statement
        .query_map(params![folder_id], |row| row.get::<_, String>(0))
        .context("failed to query existing track paths")?
        .collect::<rusqlite::Result<Vec<_>>>()
        .context("failed to collect existing track paths")?;

    for existing_path in existing_paths {
        let path = PathBuf::from(existing_path);
        if !seen_paths.contains(&path) {
            delete_track_by_path(conn, &path)?;
        }
    }

    Ok(())
}

fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS folders (
            id              INTEGER PRIMARY KEY,
            path            TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS artists (
            id              INTEGER PRIMARY KEY,
            name            TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS artwork (
            id              INTEGER PRIMARY KEY,
            source_path     TEXT,
            thumb_path      TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS albums (
            id              INTEGER PRIMARY KEY,
            title           TEXT NOT NULL,
            album_artist_id INTEGER REFERENCES artists(id),
            year            INTEGER,
            artwork_id      INTEGER REFERENCES artwork(id),
            UNIQUE(title, album_artist_id)
        );

        CREATE TABLE IF NOT EXISTS tracks (
            id                       INTEGER PRIMARY KEY,
            path                     TEXT NOT NULL UNIQUE,
            folder_id                INTEGER NOT NULL REFERENCES folders(id),
            title                    TEXT NOT NULL,
            artist_id                INTEGER REFERENCES artists(id),
            album_id                 INTEGER REFERENCES albums(id),
            genre                    TEXT,
            year                     INTEGER,
            track_number             INTEGER,
            disc_number              INTEGER,
            composer                 TEXT,
            duration_ms              INTEGER NOT NULL,
            format                   TEXT NOT NULL,
            file_size                INTEGER NOT NULL,
            replaygain_track_gain    REAL,
            replaygain_track_peak    REAL,
            replaygain_album_gain    REAL,
            replaygain_album_peak    REAL,
            artwork_id               INTEGER REFERENCES artwork(id),
            last_modified            INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_tracks_album  ON tracks(album_id);
        CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist_id);

        CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
            title, artist_name, album_title, genre, content='', contentless_delete=1
        );

        CREATE TABLE IF NOT EXISTS settings (
            key             TEXT PRIMARY KEY,
            value           TEXT NOT NULL
        );
        ",
    )
    .context("failed to create database schema")
}

fn sync_track_fts(conn: &Connection, track_id: i64) -> Result<()> {
    let (title, artist_name, album_title, genre): (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT
                t.title,
                ar.name,
                al.title,
                t.genre
             FROM tracks t
             LEFT JOIN artists ar ON ar.id = t.artist_id
             LEFT JOIN albums al ON al.id = t.album_id
             WHERE t.id = ?1",
            params![track_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .context("failed to fetch track metadata for FTS sync")?;

    conn.execute("DELETE FROM tracks_fts WHERE rowid = ?1", params![track_id])
        .context("failed to delete old track FTS row")?;

    conn.execute(
        "INSERT INTO tracks_fts (rowid, title, artist_name, album_title, genre)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![track_id, title, artist_name, album_title, genre],
    )
    .context("failed to insert track FTS row")?;

    Ok(())
}

fn build_fts_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(|token| format!("\"{}\"*", token.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn map_track_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: TrackId(row.get(0)?),
        path: PathBuf::from(row.get::<_, String>(1)?),
        folder_id: row.get(2)?,
        title: row.get(3)?,
        artist_id: row.get(4)?,
        album_id: row.get(5)?,
        genre: row.get(6)?,
        year: row.get(7)?,
        track_number: row.get(8)?,
        disc_number: row.get(9)?,
        composer: row.get(10)?,
        duration_ms: row.get(11)?,
        format: row.get(12)?,
        file_size: row.get(13)?,
        replaygain_track_gain: row.get(14)?,
        replaygain_track_peak: row.get(15)?,
        replaygain_album_gain: row.get(16)?,
        replaygain_album_peak: row.get(17)?,
        artwork_id: row.get(18)?,
        last_modified: row.get(19)?,
    })
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::iter::FromIterator;

    fn setup_connection() -> Connection {
        let conn = Connection::open_in_memory().expect("failed to open in-memory database");
        initialize(&conn).expect("failed to initialize schema");
        conn
    }

    fn insert_folder(conn: &Connection, path: &str) -> i64 {
        conn.execute("INSERT INTO folders (path) VALUES (?1)", params![path])
            .expect("failed to insert folder");
        conn.last_insert_rowid()
    }

    fn sample_track(folder_id: i64, artist_id: i64, album_id: i64) -> Track {
        Track {
            id: TrackId(1),
            path: PathBuf::from("/music/artist/album/01-test-song.flac"),
            folder_id,
            title: "Test Song".to_string(),
            artist_id: Some(artist_id),
            album_id: Some(album_id),
            genre: Some("Indie".to_string()),
            year: Some(2024),
            track_number: Some(1),
            disc_number: Some(1),
            composer: Some("Composer".to_string()),
            duration_ms: 210_000,
            format: "flac".to_string(),
            file_size: 12_345_678,
            replaygain_track_gain: Some(-5.2),
            replaygain_track_peak: Some(0.93),
            replaygain_album_gain: Some(-4.8),
            replaygain_album_peak: Some(0.98),
            artwork_id: None,
            last_modified: 1_723_532_400,
        }
    }

    #[test]
    fn list_track_items_includes_joined_display_metadata() {
        let conn = setup_connection();
        let folder_id = insert_folder(&conn, "/music");
        let artist_id =
            get_or_create_artist(&conn, "Test Artist").expect("artist upsert should succeed");
        let album_id = get_or_create_album(&conn, "Test Album", Some(artist_id), Some(2024), None)
            .expect("album upsert should succeed");
        let track = sample_track(folder_id, artist_id, album_id);

        upsert_track(&conn, &track).expect("track upsert should succeed");

        let items = list_track_items(&conn).expect("list_track_items should succeed");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].track, track);
        assert_eq!(items[0].artist_name.as_deref(), Some("Test Artist"));
        assert_eq!(items[0].album_title.as_deref(), Some("Test Album"));
        assert_eq!(items[0].folder_path, PathBuf::from("/music"));
    }

    #[test]
    fn schema_creation_is_idempotent() {
        let conn = Connection::open_in_memory().expect("failed to open in-memory database");
        initialize(&conn).expect("first schema creation should succeed");
        initialize(&conn).expect("second schema creation should succeed");

        let table_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('table', 'virtual table') AND name = 'tracks'",
                [],
                |row| row.get(0),
            )
            .expect("failed to query sqlite_master");

        assert_eq!(table_count, 1);
    }

    #[test]
    fn upsert_and_query_round_trip() {
        let conn = setup_connection();
        let folder_id = insert_folder(&conn, "/music");
        let artist_id =
            get_or_create_artist(&conn, "Test Artist").expect("artist upsert should succeed");
        let album_id = get_or_create_album(&conn, "Test Album", Some(artist_id), Some(2024), None)
            .expect("album upsert should succeed");
        let track = sample_track(folder_id, artist_id, album_id);

        upsert_track(&conn, &track).expect("track upsert should succeed");

        let tracks = list_tracks(&conn).expect("list_tracks should succeed");
        assert_eq!(tracks, vec![track.clone()]);

        let albums = list_albums(&conn).expect("list_albums should succeed");
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].title, "Test Album");

        let artists = list_artists(&conn).expect("list_artists should succeed");
        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].name, "Test Artist");

        let album_tracks =
            tracks_for_album(&conn, album_id).expect("tracks_for_album should succeed");
        assert_eq!(album_tracks, vec![track]);
    }

    #[test]
    fn prune_missing_removes_stale_rows_and_keeps_current_ones() {
        let conn = setup_connection();
        let folder_id = insert_folder(&conn, "/music");
        let artist_id =
            get_or_create_artist(&conn, "Test Artist").expect("artist upsert should succeed");
        let album_id = get_or_create_album(&conn, "Test Album", Some(artist_id), Some(2024), None)
            .expect("album upsert should succeed");

        let stale_track = sample_track(folder_id, artist_id, album_id);
        upsert_track(&conn, &stale_track).expect("stale track upsert should succeed");

        let mut current_track = sample_track(folder_id, artist_id, album_id);
        current_track.id = TrackId(2);
        current_track.path = PathBuf::from("/music/artist/album/02-current-song.flac");
        current_track.title = "Current Song".to_string();
        upsert_track(&conn, &current_track).expect("current track upsert should succeed");

        let seen_paths = HashSet::from_iter([current_track.path.clone()]);
        prune_missing(&conn, folder_id, &seen_paths).expect("prune_missing should succeed");

        let tracks = list_tracks(&conn).expect("list_tracks should succeed");
        assert_eq!(tracks, vec![current_track.clone()]);

        let search_results = search(&conn, "Current").expect("search should succeed");
        assert_eq!(search_results, vec![current_track]);
    }

    #[test]
    fn search_finds_track_by_partial_title_query() {
        let conn = setup_connection();
        let folder_id = insert_folder(&conn, "/music");
        let artist_id =
            get_or_create_artist(&conn, "Test Artist").expect("artist upsert should succeed");
        let album_id = get_or_create_album(&conn, "Test Album", Some(artist_id), Some(2024), None)
            .expect("album upsert should succeed");
        let track = sample_track(folder_id, artist_id, album_id);

        upsert_track(&conn, &track).expect("track upsert should succeed");

        let results = search(&conn, "Song").expect("search should succeed");
        assert_eq!(results, vec![track]);
    }
}
