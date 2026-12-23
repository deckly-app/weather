//! Turns a city's readings into what one key says.

use crate::display::Face;
use crate::weather::{Condition, Day, Daylight, Demo, Forecast, Place};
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

const MISSING: &str = "--";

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
        if self.mph { "MPH" } else { "KM/H" }
    }

    fn clock(self, forecast: &Forecast, time: Timestamp) -> String {
        let format = if self.twelve_hour {
            "%-I:%M%p"
        } else {
            "%H:%M"
        };
        forecast.local(time).strftime(format).to_string()
    }

    /// A clock time that fits beside a word: `2PM` rather than `2:00PM`.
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
    degrees.map_or(String::new(), |d| format!("FROM {}", compass(d)))
}

/// The face, and the condition a weather-dependent background follows.
pub fn face(place: &Place, demo: &Demo, request: Request) -> (Face, Option<Condition>) {
    let Request {
        kind, ahead, units, ..
    } = request;
    let forecast = demo.places.get(place.id);
    let hour = forecast.and_then(|f| f.hour(demo.now));
    let day = forecast.map_or_else(Day::default, |f| f.day(demo.now, ahead));
    let now = ahead == 0 && kind != Kind::Forecast;
    let condition = if now {
        hour.and_then(|h| h.condition)
    } else {
        day.condition
    };
    let date = match (ahead, forecast) {
        (0, _) => "TODAY".into(),
        (_, Some(_)) => day.date.strftime("%a").to_string().to_uppercase(),
        (_, None) => format!("+{ahead}"),
    };
    let mut face = Face {
        label: format!("DEMO {}", place.code),
        period: if now { "NOW".into() } else { date.clone() },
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
            face.kind = "TEMP";
            face.icon = include_str!("../assets/thermometer.svg");
            face.value = units.temperature(hour.and_then(|h| h.celsius));
            let (high, low) = (units.degrees(day.high), units.degrees(day.low));
            face.detail = format!("↑{high} ↓{low}");
        }
        Kind::Current | Kind::Forecast | Kind::Temperature => {
            face.value = format!("↑{}", units.temperature(day.high));
            face.second = format!("↓{}", units.temperature(day.low));
            face.detail = format!("RAIN {}", percent(day.rain.map(|(chance, _)| chance)));
        }
        Kind::Rain => {
            face.kind = "RAIN";
            face.icon = include_str!("../assets/umbrella.svg");
            if now && request.this_hour {
                face.period = "1 HR".into();
                face.value = percent(hour.and_then(|h| h.rain));
                if let (Some(forecast), Some(hour)) = (forecast, hour) {
                    let end = hour.at + jiff::SignedDuration::from_hours(1);
                    face.detail = format!("TO {}", units.hour(forecast, end));
                }
            } else {
                face.period = date;
                face.value = percent(day.rain.map(|(chance, _)| chance));
                if let (Some(forecast), Some((_, at))) = (forecast, day.rain) {
                    face.detail = format!("AT {}", units.hour(forecast, at));
                }
            }
        }
        Kind::Wind => {
            face.kind = units.speed_unit();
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
                face.detail = from(direction);
            }
        }
        Kind::Humidity => {
            face.kind = "HUMID";
            face.icon = include_str!("../assets/humidity.svg");
            face.value = if now {
                percent(hour.and_then(|h| h.humidity))
            } else {
                let mean = day.humidity.map(|(mean, ..)| whole(mean) + "%");
                mean.unwrap_or(MISSING.into())
            };
            if let Some((_, high, low)) = day.humidity {
                face.detail = format!("↑{high} ↓{low}");
            }
        }
        Kind::Sun => {
            face.period = date;
            face.icon = include_str!("../assets/horizon.svg");
            let (value, second) = match (day.sun, forecast) {
                (Some(Daylight::Times { rise, set }), Some(forecast)) => {
                    let minutes = set.duration_since(rise).as_mins();
                    if minutes > 0 {
                        face.detail = format!("{}H {}M", minutes / 60, minutes % 60);
                    }
                    let clock = |time| units.clock(forecast, time);
                    (format!("↑{}", clock(rise)), format!("↓{}", clock(set)))
                }
                (Some(Daylight::PolarNight), _) => ("POLAR".into(), "NIGHT".into()),
                _ => (format!("↑{MISSING}"), format!("↓{MISSING}")),
            };
            (face.value, face.second) = (value, second);
        }
    }
    if face.icon.is_empty() {
        let unknown = include_str!("../assets/unknown.svg");
        face.icon = condition.map_or(unknown, Condition::icon);
        face.meaning = condition.map_or("", Condition::name);
    }
    if face.meaning.is_empty() && face.value.contains(MISSING) {
        face.meaning = "No data";
    }
    (face, condition)
}
