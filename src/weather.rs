//! Places, their hourly readings and what they say about a local day.

use jiff::{SignedDuration, Timestamp, ToSpan, Zoned, civil::Date, tz::TimeZone};
use std::collections::HashMap;

pub struct Place {
    pub id: &'static str,
    pub name: &'static str,
    pub code: &'static str,
    /// Latitude and longitude.
    pub point: (f64, f64),
}

pub const PLACES: &[Place] = &[
    Place {
        id: "lon",
        point: (51.51, -0.13),
        name: "London, England, United Kingdom",
        code: "LON",
    },
    Place {
        id: "ond",
        point: (42.98, -81.25),
        name: "London, Ontario, Canada",
        code: "ONT",
    },
    Place {
        id: "syd",
        point: (-33.87, 151.21),
        name: "Sydney, New South Wales, Australia",
        code: "SYD",
    },
    Place {
        id: "lyr",
        point: (78.22, 15.65),
        name: "Longyearbyen, Svalbard, Norway",
        code: "LYR",
    },
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Sun,
    Cloud,
    Rain,
    Snow,
}

/// Readings for the hour that starts at `at`. `None` is a reading the source
/// did not give; it must never look like a zero.
#[derive(Clone, Default)]
pub struct Hour {
    pub at: Timestamp,
    pub celsius: Option<f64>,
    /// Chance of any rain or snow within the hour, in percent.
    pub rain: Option<u8>,
    pub wind_kmh: Option<f64>,
    /// Where the wind blows from, in degrees clockwise from north.
    pub wind_from: Option<f64>,
    pub humidity: Option<u8>,
    pub condition: Option<Condition>,
}

#[derive(Clone, Copy)]
pub enum Daylight {
    Times {
        rise: Timestamp,
        set: Timestamp,
    },
    /// The sun stays down all day.
    PolarNight,
}

pub struct Forecast {
    pub zone: TimeZone,
    /// In order of time.
    pub hours: Vec<Hour>,
    pub sun: Vec<(Date, Daylight)>,
}

/// One calendar day in the city, whatever the computer's time zone.
#[derive(Default)]
pub struct Day {
    pub date: Date,
    pub high: Option<f64>,
    pub low: Option<f64>,
    /// The highest chance across the whole local day.
    pub rain: Option<u8>,
    /// The highest chance of the hours not over yet, and when it is.
    pub remaining_rain: Option<(u8, Timestamp)>,
    /// The highest hourly speed, and where that wind blows from.
    pub wind: Option<(f64, Option<f64>)>,
    /// Average, highest and lowest.
    pub humidity: Option<(f64, u8, u8)>,
    /// What most hours have.
    pub condition: Option<Condition>,
    pub sun: Option<Daylight>,
}

/// The most local days on offer, today included.
pub const DAYS: usize = 7;

/// The half-open time window of a local date, which need not be 24 hours.
pub(crate) fn day_bounds(
    date: Date,
    zone: &TimeZone,
) -> Result<(Timestamp, Timestamp), jiff::Error> {
    let start = date.to_zoned(zone.clone())?.timestamp();
    let end = date.tomorrow()?.to_zoned(zone.clone())?.timestamp();
    Ok((start, end))
}

impl Forecast {
    pub fn local(&self, time: Timestamp) -> Zoned {
        time.to_zoned(self.zone.clone())
    }

    /// The hour `now` falls in.
    pub fn hour(&self, now: Timestamp) -> Option<&Hour> {
        self.hours
            .iter()
            .rfind(|hour| hour.at <= now)
            .filter(|hour| now < hour.at + 1.hour())
    }

    fn date(&self, now: Timestamp, ahead: usize) -> Date {
        let today = self.local(now).date();
        today.saturating_add((ahead as i64).days())
    }

    /// The local day's consecutive hourly slots. Fields may be absent, but
    /// a missing slot would make a partial day look like a full one.
    fn day_hours(&self, date: Date) -> Option<&[Hour]> {
        let (start, end) = day_bounds(date, &self.zone).ok()?;
        let first = self.hours.partition_point(|hour| hour.at < start);
        let past_last = self.hours.partition_point(|hour| hour.at < end);
        let hours = self.hours.get(first..past_last)?;
        let hour = SignedDuration::from_hours(1);
        let complete = hours.first()?.at == start
            && end.duration_since(hours.last()?.at) <= hour
            && hours
                .windows(2)
                .all(|pair| pair[1].at.duration_since(pair[0].at) == hour);
        complete.then_some(hours)
    }

    /// How many local days are complete, from today on; at most [`DAYS`].
    pub fn days(&self, now: Timestamp) -> usize {
        (0..DAYS)
            .take_while(|ahead| self.day_hours(self.date(now, *ahead)).is_some())
            .count()
    }

    /// The local day `ahead` days after today, empty when not covered.
    pub fn day(&self, now: Timestamp, ahead: usize) -> Day {
        let date = self.date(now, ahead);
        let mut day = Day {
            date,
            sun: self.sun.iter().find(|(d, _)| *d == date).map(|(_, s)| *s),
            ..Default::default()
        };
        let Some(hours) = self.day_hours(date) else {
            return day;
        };
        day.high = hours
            .iter()
            .filter_map(|h| h.celsius)
            .max_by(f64::total_cmp);
        day.low = hours
            .iter()
            .filter_map(|h| h.celsius)
            .min_by(f64::total_cmp);
        day.rain = hours.iter().filter_map(|h| h.rain).max();
        day.remaining_rain = hours
            .iter()
            .filter(|h| now < h.at + 1.hour())
            .filter_map(|h| Some((h.rain?, h.at)))
            // The earliest of equal chances.
            .min_by_key(|(chance, at)| (u8::MAX - chance, *at));
        day.wind = hours
            .iter()
            .filter_map(|h| Some((h.wind_kmh?, h.wind_from)))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let humid: Vec<u8> = hours.iter().filter_map(|h| h.humidity).collect();
        if let (Some(high), Some(low)) = (humid.iter().max(), humid.iter().min()) {
            let sum: f64 = humid.iter().map(|h| f64::from(*h)).sum();
            day.humidity = Some((sum / humid.len() as f64, *high, *low));
        }
        let count = |c: &Condition| hours.iter().filter(|h| h.condition == Some(*c)).count();
        day.condition = [
            Condition::Sun,
            Condition::Cloud,
            Condition::Rain,
            Condition::Snow,
        ]
        .into_iter()
        .filter(|c| count(c) > 0)
        .max_by_key(count);
        day
    }
}

/// Everything the keys show: made-up readings at a made-up moment.
pub struct Demo {
    pub now: Timestamp,
    /// By [`Place::id`].
    pub places: HashMap<&'static str, Forecast>,
}

impl Demo {
    pub fn days(&self, place: &Place) -> usize {
        self.places
            .get(place.id)
            .map_or(0, |forecast| forecast.days(self.now))
    }
}

impl Default for Demo {
    fn default() -> Self {
        crate::fixtures::demo().unwrap_or_else(|e| {
            eprintln!("Weather: no demo readings: {e}");
            Self {
                now: Timestamp::UNIX_EPOCH,
                places: HashMap::new(),
            }
        })
    }
}
