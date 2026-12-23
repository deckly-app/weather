use deckly_sdk::prelude::*;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

mod display;
mod faces;
mod fixtures;
mod weather;

use display::{Background, Face, Rgb};
use faces::{Kind, Request, Units};
use weather::{Condition, Demo, PLACES, Place};

/// One type for every key and for the plugin's defaults. An empty field was
/// never set.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Settings {
    location: String,
    coordinates: String,
    search: String,
    city: String,
    temperature: String,
    wind: String,
    clock: String,
    layout: String,
    background: String,
    color: String,
    day: String,
    period: String,
    press: String,
}

struct Spec {
    kind: Kind,
    id: &'static str,
    name: &'static str,
    tooltip: &'static str,
    icon: &'static str,
    /// What the values mean, for the form.
    about: &'static str,
}

const SPECS: [Spec; 7] = [
    Spec {
        kind: Kind::Current,
        id: "current",
        name: "Current Weather",
        tooltip: "Synthetic current conditions • offline demo",
        icon: "assets/plugin.svg",
        about: "Condition and temperature for the hour running now in the city.",
    },
    Spec {
        kind: Kind::Forecast,
        id: "forecast",
        name: "Forecast",
        tooltip: "Synthetic local-day forecast • offline demo",
        icon: "assets/forecast.svg",
        about: "↑ highest and ↓ lowest temperature of the city's local day. Detailed adds the highest hourly chance of rain or snow across the whole local day.",
    },
    Spec {
        kind: Kind::Temperature,
        id: "temperature",
        name: "Temperature",
        tooltip: "Synthetic temperature • offline demo",
        icon: "assets/thermometer.svg",
        about: "The temperature for the hour running now. Detailed adds today's ↑ highest and ↓ lowest.",
    },
    Spec {
        kind: Kind::Rain,
        id: "rain",
        name: "Rain Probability",
        tooltip: "Synthetic chance of rain or snow • offline demo",
        icon: "assets/umbrella.svg",
        about: "The highest hourly chance of rain or snow in the period. TODAY counts only the hours left until midnight in the city.",
    },
    Spec {
        kind: Kind::Wind,
        id: "wind",
        name: "Wind",
        tooltip: "Synthetic wind speed • offline demo",
        icon: "assets/wind.svg",
        about: "The wind speed for the hour running now; for another day, its highest hourly speed. Detailed adds where the wind blows from.",
    },
    Spec {
        kind: Kind::Humidity,
        id: "humidity",
        name: "Humidity",
        tooltip: "Synthetic relative humidity • offline demo",
        icon: "assets/humidity.svg",
        about: "Relative humidity for the hour running now; for another day, the average. Detailed adds the day's ↑ highest and ↓ lowest.",
    },
    Spec {
        kind: Kind::Sun,
        id: "sun",
        name: "Sunrise & Sunset",
        tooltip: "Synthetic sunrise and sunset • offline demo",
        icon: "assets/horizon.svg",
        about: "↑ sunrise and ↓ sunset on the city's own clock and date. Detailed adds the time between them.",
    },
];

fn location_form(form: &mut Form, local: bool) {
    form.note("Offline demo • All readings are synthetic.");
    let mut location = form.choice("location", "Location");
    if local {
        location = location.option("inherit", "Weather default");
    }
    location
        .option("city", "City")
        .option("point", "Coordinates")
        .default(if local { "inherit" } else { "city" });
    form.text("coordinates", "Latitude, longitude")
        .visible_when("location", "point")
        .length(1..=64)
        .placeholder("51.5, -0.1")
        .help("Decimal degrees, ±90 and ±180. Shows the nearest fixture, even if far away.");
    form.text("search", "Find a city")
        .visible_when("location", "city")
        .length(0..=80)
        .help("Filter by city, region or country. Refresh the list, then select a result.");
    form.choice("city", "Fixture city")
        .dynamic()
        .visible_when("location", "city")
        .default("lon");
}

/// A choice between two units; on a key also the plugin's default. Shown only
/// while the field in `when` has that value.
fn unit_form(
    form: &mut Form,
    (key, label): (&str, &str),
    options: [(&str, &str); 2],
    local: bool,
    when: Option<(&str, &str)>,
) {
    let mut choice = form.choice(key, label);
    if local {
        choice = choice.option("inherit", "Weather default");
    }
    if let Some((field, value)) = when {
        choice = choice.visible_when(field, value);
    }
    for (value, label) in options {
        choice = choice.option(value, label);
    }
    choice.default(if local { "inherit" } else { options[0].0 });
}

const TEMPERATURE: (&str, &str) = ("temperature", "Temperature");
const TEMPERATURES: [(&str, &str); 2] = [("c", "Celsius"), ("f", "Fahrenheit")];
const WIND: (&str, &str) = ("wind", "Wind speed");
const WINDS: [(&str, &str); 2] = [("kmh", "km/h"), ("mph", "mph")];
const CLOCK: (&str, &str) = ("clock", "Clock");
const CLOCKS: [(&str, &str); 2] = [("24", "24-hour"), ("12", "12-hour")];

fn default_form(form: &mut Form) {
    location_form(form, false);
    unit_form(form, TEMPERATURE, TEMPERATURES, false, None);
    unit_form(form, WIND, WINDS, false, None);
    unit_form(form, CLOCK, CLOCKS, false, None);
}

fn key_form(form: &mut Form, spec: &Spec) {
    form.note(spec.about);
    if spec.kind == Kind::Forecast {
        form.choice("day", "Local day")
            .dynamic()
            .default("0")
            .help("Refresh the list after changing location. An unavailable day shows Today.");
    }
    if spec.kind == Kind::Rain {
        form.choice("period", "Period")
            .option("day", "Rest of today")
            .option("hour", "This hour")
            .default("day");
    }
    form.choice("layout", "Layout")
        .option("minimal", "Minimal")
        .option("standard", "Standard")
        .option("detailed", "Detailed")
        .default("standard");
    form.choice("background", "Background")
        .option("transparent", "Transparent")
        .option("dynamic", "Follow the weather")
        .option("custom", "Custom colour")
        .default("transparent");
    form.color("color", "Background colour")
        .visible_when("background", "custom")
        .default("#102238");
    let presses = presses(spec.kind);
    let mut press = form.choice("press", "When pressed");
    for value in presses.iter().copied() {
        let label = match value {
            "refresh" => "Refresh",
            "preview" => "Preview tomorrow's forecast",
            "cycle" => "Step through the days",
            "unit" => "Switch °C and °F",
            _ => "Do nothing",
        };
        press = press.option(value, label);
    }
    press.default(presses[0]).help(
        "Other views return after ten seconds. Refresh only redraws in this demo; nothing is downloaded.",
    );
    location_form(form, true);
    let detailed = Some(("layout", "detailed"));
    let when = match spec.kind {
        Kind::Current | Kind::Forecast | Kind::Temperature => None,
        // Only their forecast preview shows a temperature.
        _ => Some(("press", "preview")),
    };
    unit_form(form, TEMPERATURE, TEMPERATURES, true, when);
    match spec.kind {
        Kind::Current => unit_form(form, WIND, WINDS, true, detailed),
        Kind::Wind => unit_form(form, WIND, WINDS, true, None),
        Kind::Rain => unit_form(form, CLOCK, CLOCKS, true, detailed),
        Kind::Sun => unit_form(form, CLOCK, CLOCKS, true, None),
        _ => {}
    }
}

/// What a press can do, the default first.
fn presses(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Current => &["preview", "refresh", "cycle", "unit", "none"],
        Kind::Forecast => &["refresh", "cycle", "unit", "none"],
        Kind::Temperature => &["refresh", "preview", "cycle", "unit", "none"],
        _ => &["refresh", "preview", "cycle", "none"],
    }
}

fn choices(field: &str, s: &Settings) -> Result<Vec<Choice>, String> {
    if field != "city" {
        return Err("Unknown field".into());
    }
    let query = s.search.to_ascii_lowercase();
    let matches: Vec<_> = PLACES
        .iter()
        .filter(|place| {
            let name = place.name.to_ascii_lowercase();
            query.split([',', ' ']).all(|word| name.contains(word))
        })
        .map(|place| Choice::new(place.id, place.name))
        .collect();
    if matches.is_empty() {
        Err("No fixture matches. Clear the search to see all cities.".into())
    } else {
        Ok(matches)
    }
}

fn day_choices(local: &Settings, globals: &Globals) -> Result<Vec<Choice>, String> {
    let place = effective(local, &globals.get())
        .place
        .ok_or("Check the fixture city or coordinates.")?;
    // SDK choice handlers get settings, not Shared. Use the same fixed
    // offline fixtures that initialize the running keys.
    static FIXTURES: OnceLock<Demo> = OnceLock::new();
    let days = FIXTURES.get_or_init(Demo::default).days(place);
    if days == 0 {
        return Err("No forecast days for this city.".into());
    }
    Ok((0..days)
        .map(|ahead| {
            let label = match ahead {
                0 => "Today".into(),
                1 => "Tomorrow".into(),
                _ => format!("In {ahead} days"),
            };
            Choice::new(ahead.to_string(), label)
        })
        .collect())
}

fn resolve(s: &Settings) -> Option<&'static Place> {
    if s.location != "point" {
        let id = if s.city.is_empty() { "lon" } else { &s.city };
        return PLACES.iter().find(|place| place.id == id);
    }
    let (lat, lon) = s.coordinates.split_once(',')?;
    let lat = lat.trim().parse::<f64>().ok()?;
    let lon = lon.trim().parse::<f64>().ok()?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    // Maximize the unit sphere dot product to minimize great-circle distance.
    let similarity = |place: &Place| {
        let (y, x) = place.point;
        lat.to_radians().sin() * y.to_radians().sin()
            + lat.to_radians().cos() * y.to_radians().cos() * (lon - x).to_radians().cos()
    };
    PLACES
        .iter()
        .max_by(|a, b| similarity(a).total_cmp(&similarity(b)))
}

/// The key's own choices over the plugin's defaults.
struct Effective {
    place: Option<&'static Place>,
    units: Units,
}

fn effective(local: &Settings, global: &Settings) -> Effective {
    let location = match local.location.as_str() {
        "" | "inherit" => global,
        _ => local,
    };
    // Whether the second of two units applies.
    let second = |local: &str, global: &str, [(first, _), (second, _)]: [(&str, &str); 2]| {
        local == second || (local != first && global == second)
    };
    Effective {
        place: resolve(location),
        units: Units {
            fahrenheit: second(&local.temperature, &global.temperature, TEMPERATURES),
            mph: second(&local.wind, &global.wind, WINDS),
            twelve_hour: second(&local.clock, &global.clock, CLOCKS),
        },
    }
}

/// The custom background until a colour is picked.
const CUSTOM: Rgb = (0x10, 0x22, 0x38);

fn background(settings: &Settings, condition: Option<Condition>) -> Background {
    let (top, bottom) = match settings.background.as_str() {
        "dynamic" => match condition {
            Some(Condition::Sun) => ((0x12, 0x5a, 0x9e), (0x2f, 0x86, 0xc4)),
            Some(Condition::Cloud) => ((0x4a, 0x56, 0x66), (0x6d, 0x7a, 0x8a)),
            Some(Condition::Rain) => ((0x1d, 0x33, 0x4a), (0x35, 0x55, 0x70)),
            Some(Condition::Snow) => ((0x3a, 0x66, 0x8c), (0x6f, 0x94, 0xb0)),
            None => ((0x2b, 0x2b, 0x30), (0x40, 0x40, 0x48)),
        },
        "custom" => {
            let color = display::hex(&settings.color).unwrap_or(CUSTOM);
            (color, color)
        }
        _ => return Background::Transparent,
    };
    Background::Fill(top, bottom)
}

/// How long a view opened by a press stays.
const RETURN: Duration = Duration::from_secs(10);

/// What a press left on the key.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum View {
    #[default]
    Normal,
    /// Tomorrow's forecast, whatever the action.
    Preview,
    /// The action's own values this many local days from today.
    Day(usize),
    OtherUnit,
}

impl View {
    fn for_days(self, days: usize) -> Self {
        match self {
            Self::Preview if days < 2 => Self::Normal,
            Self::Day(ahead) if ahead >= days => Self::Normal,
            _ => self,
        }
    }
}

/// One key of the action `SPECS[K]`.
#[derive(Default)]
struct Weather<const K: usize> {
    view: View,
    return_at: Option<Instant>,
}

/// The day a key shows when left alone.
fn base_day(kind: Kind, settings: &Settings, days: usize) -> usize {
    if kind == Kind::Forecast {
        settings
            .day
            .parse()
            .ok()
            .filter(|&day| day < days)
            .unwrap_or(0)
    } else {
        0
    }
}

impl<const K: usize> Weather<K> {
    fn draw(&self, key: &Key<Self>) {
        let local = key.settings();
        let Effective { place, units } = effective(&local, &key.globals().get());
        let (face, condition) = match place {
            Some(place) => key.shared::<Demo>().read(|demo| {
                let kind = SPECS[K].kind;
                let days = demo.days(place);
                let mut request = Request {
                    kind,
                    ahead: base_day(kind, &local, days),
                    this_hour: local.period == "hour",
                    units,
                };
                match self.view.for_days(days) {
                    View::Normal => {}
                    View::Preview => (request.kind, request.ahead) = (Kind::Forecast, 1),
                    View::Day(ahead) => request.ahead = ahead,
                    View::OtherUnit => request.units.fahrenheit = !units.fahrenheit,
                }
                faces::face(place, demo, request)
            }),
            None => (no_location(), None),
        };
        let background = background(&local, condition);
        key.set_image(&display::render(&face, &local.layout, background));
    }

    /// The key's place; flashes the key when there is none.
    fn place(&self, key: &Key<Self>) -> Option<&'static Place> {
        let place = effective(&key.settings(), &key.globals().get()).place;
        if place.is_none() {
            eprintln!("Weather: check the fixture city or coordinates");
            key.show_alert();
        }
        place
    }

    fn show(&mut self, view: View, key: &Key<Self>) {
        self.view = view;
        self.return_at = (view != View::Normal).then(|| Instant::now() + RETURN);
        if self.return_at.is_some() {
            key.every(RETURN);
        } else {
            key.stop_timer();
        }
    }

    /// The view after this one when stepping through `days` local days.
    fn step(&self, base: usize, days: usize) -> View {
        let shown = match self.view.for_days(days) {
            View::Day(ahead) => ahead,
            _ => base,
        };
        match shown + 1 {
            next if next == base => View::Normal,
            next if next < days => View::Day(next),
            _ if base == 0 => View::Normal,
            _ => View::Day(0),
        }
    }
}

fn no_location() -> Face {
    Face {
        label: "DEMO".into(),
        value: "NO LOC".into(),
        meaning: "Check location",
        icon: include_str!("../assets/location.svg"),
        error: true,
        ..Default::default()
    }
}

impl<const K: usize> Action for Weather<K> {
    const ID: &'static str = SPECS[K].id;
    const NAME: &'static str = SPECS[K].name;
    const TOOLTIP: &'static str = SPECS[K].tooltip;
    const ICON: &'static str = SPECS[K].icon;
    type Settings = Settings;

    fn key_appear(&mut self, key: &Key<Self>) {
        self.place(key);
    }

    fn key_down(&mut self, key: &Key<Self>) {
        let settings = key.settings();
        let kind = SPECS[K].kind;
        let offered = presses(kind);
        let press = offered.iter().find(|press| **press == settings.press);
        let press = *press.unwrap_or(&offered[0]);
        if press == "none" {
            return;
        }
        let Some(place) = self.place(key) else {
            return;
        };
        let days = key.shared::<Demo>().read(|demo| demo.days(place));
        if days == 0 {
            eprintln!("Weather: no readings for {}", place.name);
            key.show_alert();
            return;
        }
        let view = match press {
            "cycle" => self.step(base_day(kind, &settings, days), days),
            "preview" if self.view == View::Normal && days > 1 => View::Preview,
            "unit" if self.view == View::Normal => View::OtherUnit,
            _ => View::Normal,
        };
        self.show(view, key);
        if press == "refresh" {
            key.show_ok();
        }
    }

    /// Only the way back from another view uses the timer.
    fn tick(&mut self, key: &Key<Self>) {
        // SDK 0.0.2 can deliver a queued tick from a previous key with the
        // same context. Only this view's own deadline may close it.
        if self.return_at.is_some_and(|at| Instant::now() >= at) {
            self.show(View::Normal, key);
        }
    }

    fn settings_changed(&mut self, key: &Key<Self>) {
        self.show(View::Normal, key);
        self.place(key);
    }

    fn global_settings_changed(&mut self, key: &Key<Self>) {
        let days = self.place(key).map_or(0, |place| {
            key.shared::<Demo>().read(|demo| demo.days(place))
        });
        if self.view.for_days(days) != self.view {
            self.show(View::Normal, key);
        }
    }

    fn form(form: &mut Form) {
        key_form(form, &SPECS[K]);
    }

    fn choices(field: &str, s: &Settings, globals: &Globals) -> Result<Vec<Choice>, String> {
        if field == "day" && SPECS[K].kind == Kind::Forecast {
            day_choices(s, globals)
        } else {
            choices(field, s)
        }
    }

    /// The SDK asks after every event and every change of the readings. The
    /// key is an image of our own, so there is no SDK face to return.
    fn face(&self, key: &Key<Self>) -> Option<deckly_sdk::prelude::Face> {
        self.draw(key);
        None
    }
}

fn plugin() -> Plugin {
    Plugin::new("com.deckly.weather", "Weather")
        .version(env!("CARGO_PKG_VERSION"))
        .author("Deckly")
        .license("MIT")
        .category("Utilities")
        .description(env!("CARGO_PKG_DESCRIPTION"))
        .action::<Weather<0>>()
        .action::<Weather<1>>()
        .action::<Weather<2>>()
        .action::<Weather<3>>()
        .action::<Weather<4>>()
        .action::<Weather<5>>()
        .action::<Weather<6>>()
        .icon("assets/plugin.svg")
        .form(default_form)
        .on_choices(|field, g| choices(field, &g.get::<Settings>()))
}

fn main() {
    plugin().run_or_exit()
}

#[cfg(test)]
mod tests;
