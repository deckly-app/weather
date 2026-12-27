//! Open-Meteo's requests and answers. Everything in an answer is checked
//! before a key may show it.

use crate::weather::{Condition, Daylight, Forecast, Hour, Location, Place};
use jiff::{SignedDuration, Timestamp, civil::Date, tz::Offset, tz::TimeZone};
use serde::Deserialize;

/// The largest forecast answer read or kept; a real one is about 7 KB.
pub const MAX_FORECAST: usize = 64 * 1024;
/// Eight days of hours, with room for a clock change.
const MAX_HOURS: usize = 24 * 8 + 2;
/// The results a form lists.
pub const RESULTS: usize = 20;
/// The most the provider gives.
pub const MAX_RESULTS: usize = 100;

/// Eight variables over eight days: one billable call (up to ten variables
/// and two weeks). The eighth day completes the last hour of the seventh and
/// lets a cached forecast still offer seven days tomorrow.
pub fn forecast_query(location: Location) -> [(&'static str, String); 7] {
    let (latitude, longitude) = location.degrees();
    [
        ("latitude", latitude.to_string()),
        ("longitude", longitude.to_string()),
        (
            "hourly",
            "temperature_2m,relative_humidity_2m,precipitation_probability,weather_code,wind_speed_10m,wind_direction_10m".into(),
        ),
        ("daily", "sunrise,sunset".into()),
        ("timezone", "auto".into()),
        ("timeformat", "unixtime".into()),
        ("forecast_days", "8".into()),
    ]
}

/// Up to `count` places; a shortened name needs more, to find the right one
/// among its namesakes.
pub fn search_query(name: &str, count: usize) -> [(&'static str, String); 4] {
    [
        ("name", name.to_owned()),
        ("count", count.to_string()),
        ("language", "en".into()),
        ("format", "json".into()),
    ]
}

type Column = Vec<Option<f64>>;

#[derive(Deserialize)]
struct Answer {
    timezone: String,
    utc_offset_seconds: i32,
    hourly: Hourly,
    daily: Daily,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<i64>,
    temperature_2m: Column,
    relative_humidity_2m: Column,
    precipitation_probability: Column,
    weather_code: Column,
    wind_speed_10m: Column,
    wind_direction_10m: Column,
}

#[derive(Deserialize)]
struct Daily {
    time: Vec<i64>,
    sunrise: Vec<Option<i64>>,
    sunset: Vec<Option<i64>>,
}

const HOUR: i64 = 3600;

/// A time within a sane distance of today, so later sums cannot overflow.
fn time(seconds: i64) -> Option<Timestamp> {
    // 2000 to 2100.
    (946_684_800..4_102_444_800)
        .contains(&seconds)
        .then(|| Timestamp::from_second(seconds).ok())?
}

fn condition(code: f64) -> Option<Condition> {
    // WMO weather interpretation codes, as Open-Meteo documents them.
    match code as i64 {
        0 | 1 => Some(Condition::Sun),
        2 | 3 | 45 | 48 => Some(Condition::Cloud),
        51..=67 | 80..=82 | 95..=99 => Some(Condition::Rain),
        71..=77 | 85 | 86 => Some(Condition::Snow),
        _ => None,
    }
}

/// `None` when the answer is not a usable forecast. A single impossible
/// value only becomes a missing reading.
pub fn forecast(body: &str) -> Option<Forecast> {
    if body.len() > MAX_FORECAST {
        return None;
    }
    let answer: Answer = serde_json::from_str(body).ok()?;
    let offset = Offset::from_seconds(answer.utc_offset_seconds).ok()?;
    let zone = TimeZone::get(&answer.timezone).unwrap_or_else(|_| TimeZone::fixed(offset));

    let h = &answer.hourly;
    let columns = [
        &h.temperature_2m,
        &h.relative_humidity_2m,
        &h.precipitation_probability,
        &h.weather_code,
        &h.wind_speed_10m,
        &h.wind_direction_10m,
    ];
    let count = h.time.len();
    let ordered = h.time.windows(2).all(|pair| pair[0] < pair[1]);
    if !(1..=MAX_HOURS).contains(&count) || !ordered || columns.iter().any(|c| c.len() != count) {
        return None;
    }
    let read = |column: &Column, i: usize, low: f64, high: f64| {
        let value = column.get(i).copied().flatten()?;
        (low..=high).contains(&value).then_some(value)
    };
    let mut hours = Vec::with_capacity(count);
    for (i, seconds) in h.time.iter().enumerate() {
        // Chance and kind of precipitation describe the hour before their
        // timestamp, so this hour's are in the next record.
        let next = h
            .time
            .get(i + 1)
            .filter(|next| **next == seconds + HOUR)
            .map(|_| i + 1);
        hours.push(Hour {
            at: time(*seconds)?,
            celsius: read(&h.temperature_2m, i, -100., 70.),
            rain: next
                .and_then(|i| read(&h.precipitation_probability, i, 0., 100.))
                .map(|v| v.round() as u8),
            wind_kmh: read(&h.wind_speed_10m, i, 0., 500.),
            wind_from: read(&h.wind_direction_10m, i, 0., 360.),
            humidity: read(&h.relative_humidity_2m, i, 0., 100.).map(|v| v.round() as u8),
            condition: next
                .and_then(|i| read(&h.weather_code, i, 0., 99.))
                .and_then(condition),
        });
    }

    let d = &answer.daily;
    if d.time.len() > 16 || d.sunrise.len() != d.time.len() || d.sunset.len() != d.time.len() {
        return None;
    }
    let mut sun = Vec::with_capacity(d.time.len());
    for ((start, rise), set) in d.time.iter().zip(&d.sunrise).zip(&d.sunset) {
        // Noon, so that a clock change cannot move the date.
        let noon = time(*start)? + SignedDuration::from_hours(12);
        let date: Date = offset.to_datetime(noon).date();
        let (Some(rise), Some(set)) = (rise.and_then(time), set.and_then(time)) else {
            continue;
        };
        // The provider says "sunrise = sunset = midnight" when the sun stays
        // down, and "midnight to midnight" when it stays up.
        let length = set.duration_since(rise);
        let daylight = if length <= SignedDuration::ZERO {
            Daylight::PolarNight
        } else if rise.as_second() == *start && length >= SignedDuration::from_hours(23) {
            Daylight::PolarDay
        } else {
            Daylight::Times { rise, set }
        };
        sun.push((date, daylight));
    }
    Some(Forecast { zone, hours, sun })
}

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    results: Vec<Town>,
}

#[derive(Deserialize)]
struct Town {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: String,
    #[serde(default)]
    country: String,
}

/// The places in a search answer, each once.
pub fn places(body: &str) -> Option<Vec<Place>> {
    let found: Found = serde_json::from_str(body).ok()?;
    let mut places: Vec<Place> = Vec::new();
    for town in found.results.into_iter().take(MAX_RESULTS) {
        let Some(location) = Location::new(town.latitude, town.longitude) else {
            continue;
        };
        let mut parts = vec![town.name.trim()];
        for part in [town.admin1.trim(), town.country.trim()] {
            if !part.is_empty() && !parts.contains(&part) {
                parts.push(part);
            }
        }
        let place = Place::new(location, &parts.join(", "));
        if !place.name.is_empty() && !places.contains(&place) {
            places.push(place);
        }
    }
    Some(places)
}
