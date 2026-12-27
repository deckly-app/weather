//! Turns a city's readings into what one key says.

use crate::display::Face;
use crate::live::{Live, Trouble};
use crate::weather::{Condition, Day, Daylight, Forecast, Place};
use jiff::Timestamp;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Current,
    Forecast,
    Temperature,
    Rain,
    Wind,
    Humidity,
    Sun,
}

#[derive(Clone, Copy)]
pub struct Units {
    pub fahrenheit: bool,
    pub mph: bool,
    pub twelve_hour: bool,
}

/// Which reading of the action to show.
#[derive(Clone, Copy)]
pub struct Request {
    pub kind: Kind,
    /// Local days after today; 0 is now or today.
    pub ahead: usize,
    /// Rain Probability for the running hour only.
    pub this_hour: bool,
    pub units: Units,
}

const MISSING: &str = "–";

fn whole(value: f64) -> String {
    // Adding zero turns a rounded "-0" into "0".
    format!("{:.0}", value.round() + 0.)
}

impl Units {
    fn degrees(self, celsius: Option<f64>) -> String {
        let shown = |c: f64| whole(if self.fahrenheit { c * 1.8 + 32. } else { c });
        celsius.map_or(MISSING.into(), shown)
    }

    fn temperature(self, celsius: Option<f64>) -> String {
        let unit = if self.fahrenheit { "°F" } else { "°C" };
        match celsius {
            Some(_) => self.degrees(celsius) + unit,
            None => MISSING.into(),
        }
    }

    fn speed(self, kmh: Option<f64>) -> String {
        let shown = |v: f64| whole(if self.mph { v / 1.609344 } else { v });
        kmh.map_or(MISSING.into(), shown)
    }

    fn speed_unit(self) -> &'static str {
        if self.mph { "mph" } else { "km/h" }
    }

    fn clock(self, forecast: &Forecast, time: Timestamp) -> String {
        let format = if self.twelve_hour {
            "%-I:%M %p"
        } else {
            "%H:%M"
        };
        forecast.local(time).strftime(format).to_string()
    }

    /// A clock time that fits beside a word: `2 PM` rather than `2:00 PM`.
    fn hour(self, forecast: &Forecast, time: Timestamp) -> String {
        let clock = self.clock(forecast, time);
        if self.twelve_hour {
            clock.replace(":00", "")
        } else {
            clock
        }
    }
}

impl Condition {
    fn name(self) -> &'static str {
        match self {
            Self::Sun => "Sun",
            Self::Cloud => "Cloud",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Sun => include_str!("../assets/sun.svg"),
            Self::Cloud => include_str!("../assets/cloud.svg"),
            Self::Rain => include_str!("../assets/rain.svg"),
            Self::Snow => include_str!("../assets/snow.svg"),
        }
    }
}

fn percent(value: Option<u8>) -> String {
    value.map_or(MISSING.into(), |v| format!("{v}%"))
}

fn compass(degrees: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    // `as` keeps odd input in range; the modulo keeps it in the table.
    POINTS[(degrees.rem_euclid(360.) / 45.).round() as usize % 8]
}

fn from(degrees: Option<f64>) -> String {
    degrees.map_or(String::new(), |d| format!("from {}", compass(d)))
}

/// Why there is nothing to show for a place, in words that fit a key.
fn no_reading(place: &Place, trouble: Option<Trouble>) -> Face {
    let (value, meaning) = match trouble {
        None => ("…", "Loading"),
        Some(Trouble::Offline) => ("Offline", "No connection to Open-Meteo"),
        Some(Trouble::Limited) => ("Limit", "Open-Meteo request limit reached"),
        Some(Trouble::Key) => ("API key", "Check the Open-Meteo API key"),
        Some(Trouble::MissingKey) => ("API key", "Enter the Open-Meteo API key"),
        Some(Trouble::Service) => ("No data", "Open-Meteo gave no usable answer"),
    };
    Face {
        label: place.label(),
        value: value.into(),
        meaning,
        icon: include_str!("../assets/unknown.svg"),
        error: trouble.is_some(),
        ..Default::default()
    }
}

/// The face, and the condition a weather-dependent background follows.
pub fn face(place: &Place, live: &Live, request: Request) -> (Face, Option<Condition>) {
    let Request {
        kind, ahead, units, ..
    } = request;
    let reading = match live.shown(place.location) {
        Ok(reading) => reading,
        Err(trouble) => return (no_reading(place, trouble), None),
    };
    let time = live.now();
    let forecast = &reading.forecast;
    let hour = forecast.hour(time);
    let day: Day = forecast.day(time, ahead);
    let now = ahead == 0 && kind != Kind::Forecast;
    let condition = if now {
        hour.and_then(|h| h.condition)
    } else {
        day.condition
    };
    let date = match ahead {
        0 => "Today".into(),
        _ => day.date.strftime("%a").to_string(),
    };
    let mut face = Face {
        label: place.label(),
        age: live.age(reading),
        period: if now { "Now".into() } else { date.clone() },
        dated: !now,
        ..Default::default()
    };
    match kind {
        Kind::Current if now => {
            face.period.clear();
            face.value = units.temperature(hour.and_then(|h| h.celsius));
            let wind = units.speed(hour.and_then(|h| h.wind_kmh));
            face.detail = format!("{wind} {}", units.speed_unit());
        }
        Kind::Temperature if now => {
            face.kind = "Temperature";
            face.icon = include_str!("../assets/thermometer.svg");
            face.value = units.temperature(hour.and_then(|h| h.celsius));
            let (high, low) = (units.degrees(day.high), units.degrees(day.low));
            face.detail = format!("↑{high}° ↓{low}°");
        }
        Kind::Current | Kind::Forecast | Kind::Temperature => {
            face.value = format!("↑{}", units.temperature(day.high));
            face.second = format!("↓{}", units.temperature(day.low));
            face.detail = format!("Rain {}", percent(day.rain));
        }
        Kind::Rain => {
            face.kind = "Rain";
            face.icon = include_str!("../assets/umbrella.svg");
            if now && request.this_hour {
                face.period = "This hour".into();
                face.dated = true;
                face.value = percent(hour.and_then(|h| h.rain));
                if let Some(hour) = hour {
                    let end = hour.at + jiff::SignedDuration::from_hours(1);
                    face.detail = format!("to {}", units.hour(forecast, end));
                }
            } else {
                face.period = date;
                face.value = percent(day.remaining_rain.map(|(chance, _)| chance));
                if let Some((_, at)) = day.remaining_rain {
                    face.detail = format!("at {}", units.hour(forecast, at));
                }
            }
        }
        Kind::Wind => {
            face.kind = "Wind";
            face.icon = include_str!("../assets/wind.svg");
            let (speed, direction) = if now {
                (
                    hour.and_then(|h| h.wind_kmh),
                    hour.and_then(|h| h.wind_from),
                )
            } else {
                (day.wind.map(|w| w.0), day.wind.and_then(|w| w.1))
            };
            face.value = units.speed(speed);
            if speed.is_some() {
                face.unit = units.speed_unit();
                face.detail = from(direction);
            }
        }
        Kind::Humidity => {
            face.kind = "Humidity";
            face.icon = include_str!("../assets/humidity.svg");
            face.value = if now {
                percent(hour.and_then(|h| h.humidity))
            } else {
                let mean = day.humidity.map(|(mean, ..)| whole(mean) + "%");
                mean.unwrap_or(MISSING.into())
            };
            if let Some((_, high, low)) = day.humidity {
                face.detail = format!("↑{high}% ↓{low}%");
            }
        }
        Kind::Sun => {
            face.kind = "Sun";
            face.stacked = true;
            face.period = date;
            face.icon = include_str!("../assets/horizon.svg");
            let (value, second) = match day.sun {
                Some(Daylight::Times { rise, set }) => {
                    let minutes = set.duration_since(rise).as_mins();
                    if minutes > 0 {
                        face.detail = format!("{} h {} min", minutes / 60, minutes % 60);
                    }
                    let clock = |time| units.clock(forecast, time);
                    (format!("↑{}", clock(rise)), format!("↓{}", clock(set)))
                }
                Some(Daylight::PolarNight) => ("Polar".into(), "night".into()),
                Some(Daylight::PolarDay) => ("Polar".into(), "day".into()),
                _ => (format!("↑{MISSING}"), format!("↓{MISSING}")),
            };
            (face.value, face.second) = (value, second);
        }
    }
    if face.icon.is_empty() {
        let unknown = include_str!("../assets/unknown.svg");
        face.icon = condition.map_or(unknown, Condition::icon);
        face.meaning = condition.map_or("", Condition::name);
        if now && condition == Some(Condition::Sun) && forecast.night(time) {
            face.icon = include_str!("../assets/moon.svg");
            face.meaning = "Clear";
        }
    }
    if face.meaning.is_empty() && face.value.contains(MISSING) {
        face.meaning = "No data";
    }
    (face, condition)
}
