use std::path::{Path, PathBuf};

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, ItemKey};
use thiserror::Error;

const UNKNOWN_ARTIST: &str = "Unknown Artist";
const UNKNOWN_ALBUM: &str = "Unknown Album";

#[derive(Debug, Clone, PartialEq)]
pub struct TrackMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<i32>,
    pub disc_number: Option<i32>,
    pub composer: Option<String>,
    pub duration_ms: i64,
    pub format: String,
    pub replaygain_track_gain: Option<f64>,
    pub replaygain_track_peak: Option<f64>,
    pub replaygain_album_gain: Option<f64>,
    pub replaygain_album_peak: Option<f64>,
}

#[derive(Debug, Error)]
pub enum MetadataError {
    #[error("failed to read metadata from {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: lofty::error::FileParseError,
    },
}

pub fn extract(path: &Path) -> Result<TrackMetadata, MetadataError> {
    let tagged_file = lofty::read_from_path(path).map_err(|source| MetadataError::Read {
        path: path.to_path_buf(),
        source,
    })?;

    let properties = tagged_file.properties();
    let duration_ms = properties.duration().as_millis().min(i64::MAX as u128) as i64;
    let format = infer_format(path);
    let fallback_title = path
        .file_stem()
        .and_then(|value| value.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned());

    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());

    let title = tag
        .and_then(|tag| tag.title().map(|value| value.into_owned()))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(fallback_title);
    let artist = tag
        .and_then(|tag| tag.artist().map(|value| value.into_owned()))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| UNKNOWN_ARTIST.to_string());
    let album = tag
        .and_then(|tag| tag.album().map(|value| value.into_owned()))
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| UNKNOWN_ALBUM.to_string());
    let album_artist = tag
        .and_then(|tag| tag.get_string(ItemKey::AlbumArtist))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let genre = tag
        .and_then(|tag| tag.genre().map(|value| value.into_owned()))
        .filter(|value| !value.trim().is_empty());
    let year = tag.and_then(extract_year);
    let track_number = tag
        .and_then(|tag| tag.track())
        .and_then(|value| i32::try_from(value).ok());
    let disc_number = tag
        .and_then(|tag| tag.disk())
        .and_then(|value| i32::try_from(value).ok());
    let composer = tag
        .and_then(|tag| tag.get_string(ItemKey::Composer))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let replaygain_track_gain =
        tag.and_then(|tag| extract_gain(tag, ItemKey::ReplayGainTrackGain, ItemKey::R128TrackGain));
    let replaygain_track_peak = tag.and_then(|tag| extract_peak(tag, ItemKey::ReplayGainTrackPeak));
    let replaygain_album_gain =
        tag.and_then(|tag| extract_gain(tag, ItemKey::ReplayGainAlbumGain, ItemKey::R128AlbumGain));
    let replaygain_album_peak = tag.and_then(|tag| extract_peak(tag, ItemKey::ReplayGainAlbumPeak));

    Ok(TrackMetadata {
        title,
        artist,
        album,
        album_artist,
        genre,
        year,
        track_number,
        disc_number,
        composer,
        duration_ms,
        format,
        replaygain_track_gain,
        replaygain_track_peak,
        replaygain_album_gain,
        replaygain_album_peak,
    })
}

fn infer_format(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();

    match extension.as_str() {
        "flac" => "flac",
        "mp3" => "mp3",
        "wav" => "wav",
        "ogg" | "oga" => "ogg",
        "opus" => "opus",
        "m4a" => "m4a",
        "aac" => "aac",
        other => other,
    }
    .to_string()
}

fn extract_year(tag: &lofty::tag::Tag) -> Option<i32> {
    tag.get_string(ItemKey::Year)
        .and_then(parse_year)
        .or_else(|| tag.date().map(|timestamp| i32::from(timestamp.year)))
}

fn parse_year(value: &str) -> Option<i32> {
    let digits: String = value.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.len() >= 4 {
        digits[..4].parse::<i32>().ok()
    } else {
        value.parse::<i32>().ok()
    }
}

fn extract_gain(tag: &lofty::tag::Tag, replaygain_key: ItemKey, r128_key: ItemKey) -> Option<f64> {
    tag.get_string(replaygain_key)
        .and_then(parse_gain_db)
        .or_else(|| tag.get_string(r128_key).and_then(parse_r128_gain_db))
}

fn extract_peak(tag: &lofty::tag::Tag, key: ItemKey) -> Option<f64> {
    tag.get_string(key).and_then(parse_peak)
}

fn parse_gain_db(value: &str) -> Option<f64> {
    let normalized = value
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("DB")
        .trim();
    normalized.parse::<f64>().ok()
}

fn parse_peak(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok()
}

fn parse_r128_gain_db(value: &str) -> Option<f64> {
    value.trim().parse::<f64>().ok().map(|raw| raw / 256.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infer_format_maps_supported_extensions() {
        assert_eq!(infer_format(Path::new("song.flac")), "flac");
        assert_eq!(infer_format(Path::new("song.oga")), "ogg");
        assert_eq!(infer_format(Path::new("song.opus")), "opus");
        assert_eq!(infer_format(Path::new("song.m4a")), "m4a");
    }

    #[test]
    fn parse_gain_and_r128_values() {
        assert_eq!(parse_gain_db("-7.43 dB"), Some(-7.43));
        assert_eq!(parse_gain_db("1.25"), Some(1.25));
        assert_eq!(parse_r128_gain_db("-512"), Some(-2.0));
        assert_eq!(parse_peak("0.9234"), Some(0.9234));
    }

    #[test]
    fn parse_year_supports_full_dates() {
        assert_eq!(parse_year("2024-03-18"), Some(2024));
        assert_eq!(parse_year("1999"), Some(1999));
        assert_eq!(parse_year("unknown"), None);
    }
}
