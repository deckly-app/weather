//! Synthetic readings, for tests only: the plugin itself is built without
//! them. Nobody measured or forecast them.

use crate::weather::{
    Condition::{self, Cloud, Rain, Snow, Sun},
    Daylight, Forecast, Hour, day_bounds,
};
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};

/// Synthetic forecasts at a made-up moment.
pub struct Demo {
    pub now: Timestamp,
    /// By the short names earlier versions saved.
    pub places: std::collections::HashMap<&'static str, Forecast>,
}

/// Wednesday 23:30 in London and Thursday already in Sydney and Svalbard.
const NOW: &str = "2026-01-14T23:30:00Z";

/// One local day: high and low °C, highest rain chance %, highest wind km/h,
/// average humidity %, condition.
type Row = (
    Option<(f64, f64)>,
    Option<f64>,
    Option<f64>,
    Option<u8>,
    Option<Condition>,
);

const fn row(high: i8, low: i8, rain: u8, wind: u8, humidity: u8, condition: Condition) -> Row {
    (
        Some((high as f64, low as f64)),
        Some(rain as f64),
        Some(wind as f64),
        Some(humidity),
        Some(condition),
    )
}

struct City {
    id: &'static str,
    zone: &'static str,
    /// The current hour: °C, rain chance %, wind km/h, humidity %.
    now: (f64, u8, Option<f64>, Option<u8>),
    wind_from: f64,
    /// Local sunrise and sunset today, in minutes after midnight.
    sun: Option<(i64, i64)>,
    days: &'static [Row],
}

const CITIES: &[City] = &[
    City {
        id: "lon",
        zone: "Europe/London",
        now: (12., 80, Some(18.), Some(88)),
        wind_from: 225.,
        sun: Some((8 * 60, 16 * 60 + 17)),
        days: &[
            row(13, 7, 85, 26, 84, Rain),
            row(11, 5, 40, 20, 78, Cloud),
            row(8, 2, 10, 12, 71, Sun),
            row(9, 3, 20, 15, 76, Cloud),
            row(10, 6, 70, 31, 86, Rain),
            row(7, 1, 30, 22, 80, Cloud),
            row(3, -2, 55, 17, 82, Snow),
        ],
    },
    City {
        id: "ond",
        zone: "America/Toronto",
        now: (-5., 65, Some(24.), Some(79)),
        wind_from: 315.,
        sun: Some((7 * 60 + 52, 17 * 60 + 12)),
        days: &[
            row(-4, -12, 75, 29, 80, Snow),
            row(-7, -15, 35, 21, 72, Cloud),
            row(-10, -19, 5, 14, 64, Sun),
            row(-6, -13, 60, 26, 77, Snow),
            row(-2, -8, 45, 33, 81, Cloud),
            row(1, -4, 65, 28, 85, Rain),
            row(-3, -11, 25, 19, 74, Cloud),
        ],
    },
    City {
        id: "syd",
        zone: "Australia/Sydney",
        now: (30., 2, Some(11.), Some(48)),
        wind_from: 45.,
        sun: Some((5 * 60 + 59, 20 * 60 + 8)),
        days: &[
            row(33, 22, 5, 24, 52, Sun),
            row(25, 20, 65, 38, 74, Rain),
            row(27, 19, 30, 22, 66, Cloud),
            row(29, 20, 10, 18, 58, Sun),
            row(35, 23, 0, 27, 41, Sun),
            row(31, 22, 45, 34, 63, Cloud),
            row(26, 19, 70, 29, 77, Rain),
        ],
    },
    // Polar night, five days and gaps, to show what a key does without data.
    City {
        id: "lyr",
        zone: "Arctic/Longyearbyen",
        now: (-11., 20, None, None),
        wind_from: 90.,
        sun: None,
        days: &[
            (Some((-9., -16.)), Some(30.), None, None, Some(Snow)),
            (Some((-12., -18.)), None, Some(30.), Some(70), Some(Cloud)),
            (None, Some(15.), Some(24.), Some(66), None),
            row(-14, -21, 10, 18, 62, Sun),
            row(-10, -17, 55, 41, 78, Snow),
        ],
    },
];

pub fn demo() -> Result<Demo, jiff::Error> {
    demo_at(NOW.parse()?)
}

pub fn demo_at(now: Timestamp) -> Result<Demo, jiff::Error> {
    let mut places = std::collections::HashMap::new();
    for city in CITIES {
        places.insert(city.id, forecast(city, now)?);
    }
    Ok(Demo { now, places })
}

fn forecast(city: &City, now: Timestamp) -> Result<Forecast, jiff::Error> {
    let zone = TimeZone::get(city.zone)?;
    let today = now.to_zoned(zone.clone()).date();
    let mut hours = Vec::new();
    let mut sun = Vec::new();
    for (ahead, row) in (0_i64..).zip(city.days) {
        let date = today.checked_add(ahead.days())?;
        let (start, end) = day_bounds(date, &zone)?;
        for at in start.series(1.hour()).take_while(|at| *at < end) {
            let hour = at.to_zoned(zone.clone()).hour();
            hours.push(reading(city, row, hour, at));
        }
        sun.push((date, daylight(city, ahead, date, &zone)?));
    }
    if let Some(hour) = hours
        .iter_mut()
        .find(|h| h.at <= now && now < h.at + 1.hour())
    {
        let (celsius, rain, wind, humidity) = city.now;
        hour.celsius = Some(celsius);
        hour.rain = Some(rain);
        hour.wind_kmh = wind;
        hour.humidity = humidity;
    }
    Ok(Forecast { zone, hours, sun })
}

/// Lowest until 5:00, highest at 14:00, straight lines between.
fn reading(city: &City, row: &Row, hour: i8, at: Timestamp) -> Hour {
    let (temperature, rain, wind, humidity, condition) = *row;
    let warmth = (1. - f64::from((hour - 14).abs()) / 9.).max(0.);
    Hour {
        at,
        celsius: temperature.map(|(high, low)| low + (high - low) * warmth),
        rain: rain.map(|top| (top * warmth).round() as u8),
        wind_kmh: wind.map(|top| top * (0.6 + 0.4 * warmth)),
        wind_from: wind.map(|_| city.wind_from),
        humidity: humidity.map(|mean| if hour < 12 { mean + 6 } else { mean - 6 }),
        condition,
    }
}

fn daylight(city: &City, ahead: i64, date: Date, zone: &TimeZone) -> Result<Daylight, jiff::Error> {
    let Some((rise, set)) = city.sun else {
        return Ok(Daylight::PolarNight);
    };
    let time = |minutes: i64| {
        let time = date.at(0, 0, 0, 0).checked_add(minutes.minutes())?;
        Ok::<_, jiff::Error>(time.to_zoned(zone.clone())?.timestamp())
    };
    Ok(Daylight::Times {
        rise: time(rise - ahead)?,
        set: time(set + ahead)?,
    })
}
