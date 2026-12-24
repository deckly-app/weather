//! Places, their hourly readings and what they say about a local day.

use jiff::{SignedDuration, Timestamp, ToSpan, Zoned, civil::Date, tz::TimeZone};

/// A point as it is sent to the provider and shared by keys: hundredths of a
/// degree, about a kilometre. Finer input says more about the user than the
/// forecast grid can use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Location {
    latitude: i32,
    longitude: i32,
}

impl Location {
    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            return None;
        }
        let hundredths = |degrees: f64| (degrees * 100.).round() as i32;
        Some(Self {
            latitude: hundredths(latitude),
            // The same meridian.
            longitude: match hundredths(longitude) {
                -18000 => 18000,
                other => other,
            },
        })
    }

    pub fn degrees(self) -> (f64, f64) {
        (
            f64::from(self.latitude) / 100.,
            f64::from(self.longitude) / 100.,
        )
    }
}

/// `51.5, -0.1`.
pub fn coordinates(text: &str) -> Option<Location> {
    let (latitude, longitude) = text.split_once(',')?;
    Location::new(
        latitude.trim().parse().ok()?,
        longitude.trim().parse().ok()?,
    )
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Place {
    pub location: Location,
    /// Name, region and country; empty for bare coordinates.
    pub name: String,
}

/// Where a new key points, and what earlier versions saved as a city.
const KNOWN: [(&str, &str); 4] = [
    ("lon", "51.51,-0.13,London, England, United Kingdom"),
    ("ond", "42.98,-81.23,London, Ontario, Canada"),
    ("syd", "-33.87,151.21,Sydney, New South Wales, Australia"),
    (
        "lyr",
        "78.22,15.65,Longyearbyen, Svalbard, Svalbard and Jan Mayen",
    ),
];
pub const DEFAULT_CITY: &str = KNOWN[0].1;

/// Letters that fit in a choice's value beside the coordinates.
const MAX_NAME_BYTES: usize = 200;
/// What the 60 pixels of a key's first line can still show.
const MAX_LABEL: usize = 11;

impl Place {
    pub fn new(location: Location, name: &str) -> Self {
        let mut name: String = name.chars().filter(|c| !c.is_control()).collect();
        let mut end = MAX_NAME_BYTES.min(name.len());
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        Self { location, name }
    }

    /// The value of the City field: everything a key needs, so that showing
    /// it never takes another search.
    pub fn value(&self) -> String {
        let (latitude, longitude) = self.location.degrees();
        format!("{latitude},{longitude},{}", self.name)
    }

    pub fn from_value(value: &str) -> Option<Self> {
        let known = KNOWN.iter().find(|(id, _)| *id == value);
        let value = match known {
            Some((_, value)) => value,
            None if value.is_empty() => DEFAULT_CITY,
            None => value,
        };
        let mut parts = value.splitn(3, ',');
        let latitude = parts.next()?.trim().parse().ok()?;
        let longitude = parts.next()?.trim().parse().ok()?;
        let location = Location::new(latitude, longitude)?;
        Some(Self::new(location, parts.next().unwrap_or_default()))
    }

    /// Capitals for the key's own lettering: the name without region and
    /// country, or the coordinates when it has no Latin letters.
    pub fn label(&self) -> String {
        let town = self.name.split(',').next().unwrap_or_default();
        let folded: String = town.chars().flat_map(fold).collect();
        let mut words = folded.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.bytes().any(|b| b.is_ascii_alphanumeric()) {
            let (latitude, longitude) = self.location.degrees();
            return format!("{latitude:.1} {longitude:.1}");
        }
        if words.len() > MAX_LABEL {
            // Only ASCII is left.
            words.truncate(MAX_LABEL - 1);
            words = format!("{}.", words.trim_end_matches([' ', '-', '.', '\'']));
        }
        words
    }
}

/// A letter as the key's lettering has it; nothing for one it lacks.
fn fold(c: char) -> impl Iterator<Item = char> {
    let c = c.to_uppercase().next().unwrap_or(c);
    let plain = match c {
        'A'..='Z' | '0'..='9' | ' ' | '-' | '.' | '\'' => {
            return [Some(c), None].into_iter().flatten();
        }
        '’' | 'ʻ' | '‘' => "'",
        'À'..='Å' | 'Ā' | 'Ă' | 'Ą' | 'Ǎ' | 'Ạ'..='Ặ' => "A",
        'Æ' => "AE",
        'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => "C",
        'Ð' | 'Ď' | 'Đ' => "D",
        'È'..='Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' | 'Ə' | 'Ẹ'..='Ệ' => "E",
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => "G",
        'Ĥ' | 'Ħ' | 'Ḥ' | 'Ḩ' => "H",
        'Ì'..='Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' | 'Ỉ' | 'Ị' => "I",
        'Ĵ' => "J",
        'Ķ' | 'Ḵ' => "K",
        'Ĺ' | 'Ļ' | 'Ľ' | 'Ŀ' | 'Ł' => "L",
        'Ñ' | 'Ń' | 'Ņ' | 'Ň' => "N",
        'Ò'..='Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' | 'Ơ' | 'Ọ'..='Ợ' => "O",
        'Œ' => "OE",
        'Ŕ' | 'Ŗ' | 'Ř' => "R",
        'Ś' | 'Ŝ' | 'Ş' | 'Š' | 'Ș' | 'Ṣ' => "S",
        'Þ' => "TH",
        'Ţ' | 'Ť' | 'Ŧ' | 'Ț' | 'Ṭ' => "T",
        'Ù'..='Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' | 'Ư' | 'Ụ'..='Ự' => "U",
        'Ŵ' => "W",
        'Ý' | 'Ŷ' | 'Ÿ' | 'Ỳ'..='Ỹ' => "Y",
        'Ź' | 'Ż' | 'Ž' | 'Ẓ' => "Z",
        _ => "",
    };
    let mut letters = plain.chars();
    [letters.next(), letters.next()].into_iter().flatten()
}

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
    /// The sun stays up all day.
    PolarDay,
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

    /// Whether the sun is down in the city; false when the source does not
    /// say.
    pub fn night(&self, now: Timestamp) -> bool {
        // Yesterday's sunset can come after midnight.
        let today = self.date(now, 0);
        let days = [today.yesterday().ok(), Some(today)];
        let mut known = false;
        for (date, daylight) in &self.sun {
            if !days.contains(&Some(*date)) {
                continue;
            }
            match daylight {
                Daylight::Times { rise, set } if (*rise..*set).contains(&now) => return false,
                Daylight::PolarDay if *date == today => return false,
                _ => known |= *date == today,
            }
        }
        known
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
