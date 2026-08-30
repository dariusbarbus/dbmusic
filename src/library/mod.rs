#![allow(dead_code)]

use std::path::PathBuf;

pub mod artwork;
pub mod database;
pub mod metadata;
pub mod scanner;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackId(pub i64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artist {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    pub id: i64,
    pub title: String,
    pub album_artist_id: Option<i64>,
    pub year: Option<i32>,
    pub artwork_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub path: PathBuf,
    pub folder_id: i64,
    pub title: String,
    pub artist_id: Option<i64>,
    pub album_id: Option<i64>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<i32>,
    pub disc_number: Option<i32>,
    pub composer: Option<String>,
    pub duration_ms: i64,
    pub format: String,
    pub file_size: i64,
    pub replaygain_track_gain: Option<f64>,
    pub replaygain_track_peak: Option<f64>,
    pub replaygain_album_gain: Option<f64>,
    pub replaygain_album_peak: Option<f64>,
    pub artwork_id: Option<i64>,
    pub last_modified: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackListItem {
    pub track: Track,
    pub artist_name: Option<String>,
    pub album_title: Option<String>,
    pub folder_path: PathBuf,
}
