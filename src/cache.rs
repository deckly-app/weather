//! The last forecasts on disk, so a start without a connection has
//! something to show. It never holds the API key: only places, times and the
//! provider's answers as they came, which are checked again when read.

use crate::live::SKEW;
use crate::provider::{self, MAX_FORECAST};
use crate::weather::{Forecast, Location};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// More places than one deck has keys.
pub const MAX_PLACES: usize = 32;
/// JSON escapes can double an answer.
const MAX_FILE: u64 = (MAX_PLACES * MAX_FORECAST * 2) as u64;
/// Nothing in a forecast reaches further.
const MAX_AGE: SignedDuration = SignedDuration::from_hours(8 * 24);

#[derive(Serialize, Deserialize)]
struct Saved {
    latitude: f64,
    longitude: f64,
    fetched: i64,
    answer: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Contents {
    places: Vec<Saved>,
}

/// One place's last good answer.
pub struct Kept {
    pub location: Location,
    pub fetched: Timestamp,
    pub answer: String,
}

/// `~/.cache` on Linux, `~/Library/Caches` on macOS and `%LOCALAPPDATA%` on
/// Windows: per user, and nothing is lost when it is cleaned.
pub fn path() -> Option<PathBuf> {
    let folder = dirs::cache_dir()?.join("com.deckly.weather");
    Some(folder.join("forecasts.json"))
}

/// Every usable place in the file. A missing file is an empty cache; a
/// damaged one is an error, or loses only its damaged places.
pub fn load(path: &Path, now: Timestamp) -> io::Result<Vec<(Kept, Forecast)>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut text = String::new();
    file.take(MAX_FILE + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_FILE {
        return Err(io::Error::other("the file is too large"));
    }
    // The reason could quote the file; it is not worth logging.
    let contents: Contents =
        serde_json::from_str(&text).map_err(|_| io::Error::other("the file is damaged"))?;
    let usable = |saved: Saved| {
        let fetched = Timestamp::from_second(saved.fetched).ok()?;
        let age = now.duration_since(fetched);
        if age < -SKEW || age > MAX_AGE {
            return None;
        }
        let forecast = provider::forecast(&saved.answer)?;
        let kept = Kept {
            location: Location::new(saved.latitude, saved.longitude)?,
            fetched,
            answer: saved.answer,
        };
        Some((kept, forecast))
    };
    let places = contents.places.into_iter().take(MAX_PLACES);
    Ok(places.filter_map(usable).collect())
}

/// Replaces the file in one step: a crash leaves the old or the new one.
pub fn save<'a>(path: &Path, kept: impl Iterator<Item = &'a Kept>) -> io::Result<()> {
    let places = kept.take(MAX_PLACES).map(|kept| {
        let (latitude, longitude) = kept.location.degrees();
        Saved {
            latitude,
            longitude,
            fetched: kept.fetched.as_second(),
            answer: kept.answer.clone(),
        }
    });
    let contents = Contents {
        places: places.collect(),
    };
    let text = serde_json::to_vec(&contents)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("json.new");
    let written = private(&new)
        .and_then(|mut file| {
            file.write_all(&text)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&new, path));
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    written
}

/// The places someone follows are theirs alone. Per-user folders on Windows
/// already keep other accounts out.
fn private(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}
