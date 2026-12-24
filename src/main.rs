use deckly_sdk::prelude::*;
use jiff::{SignedDuration, Timestamp};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

mod cache;
mod display;
mod faces;
#[cfg(test)]
mod fixtures;
mod http;
mod live;
mod provider;
mod search;
mod service;
mod weather;

use display::{Background, Face, Rgb};
use faces::{Kind, Request, Units};
use http::{Access, ApiKey, Http};
use live::Live;
use search::Finder;
use service::{Event, Limiter, Service, Setup};
use weather::{Condition, DAYS, DEFAULT_CITY, Place};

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

/// The rest of the plugin's own settings; keys have none of these.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Account {
    access: String,
    api_key: String,
    refresh: f64,
}

/// Minutes between two requests for one place.
const REFRESH: std::ops::RangeInclusive<u32> = 10..=180;
const DEFAULT_REFRESH: u32 = 15;

impl Account {
    fn access(&self) -> Access {
        if self.access != "customer" {
            return Access::Free;
        }
        // An empty key can also be a locked secret store.
        ApiKey::new(&self.api_key).map_or(Access::MissingKey, Access::Customer)
    }

    fn interval(&self) -> SignedDuration {
        let minutes = if self.refresh > 0. {
            self.refresh
                .clamp(f64::from(*REFRESH.start()), f64::from(*REFRESH.end()))
        } else {
            f64::from(DEFAULT_REFRESH)
        };
        SignedDuration::from_mins(minutes as i64)
    }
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
        tooltip: "Condition and temperature now, for any city",
        icon: "assets/plugin.svg",
        about: "Forecast condition and temperature for the hour running now in the city.",
    },
    Spec {
        kind: Kind::Forecast,
        id: "forecast",
        name: "Forecast",
        tooltip: "Highest and lowest temperature of a local day",
        icon: "assets/forecast.svg",
        about: "↑ highest and ↓ lowest temperature of the city's local day. Detailed adds the highest hourly chance of rain or snow across the whole local day.",
    },
    Spec {
        kind: Kind::Temperature,
        id: "temperature",
        name: "Temperature",
        tooltip: "Temperature now, for any city",
        icon: "assets/thermometer.svg",
        about: "The temperature for the hour running now. Detailed adds today's ↑ highest and ↓ lowest.",
    },
    Spec {
        kind: Kind::Rain,
        id: "rain",
        name: "Rain Probability",
        tooltip: "Chance of rain or snow today or this hour",
        icon: "assets/umbrella.svg",
        about: "The highest hourly chance of rain or snow in the period. TODAY counts only the hours left until midnight in the city.",
    },
    Spec {
        kind: Kind::Wind,
        id: "wind",
        name: "Wind",
        tooltip: "Wind speed and direction now",
        icon: "assets/wind.svg",
        about: "The wind speed for the hour running now; for another day, its highest hourly speed. Detailed adds where the wind blows from.",
    },
    Spec {
        kind: Kind::Humidity,
        id: "humidity",
        name: "Humidity",
        tooltip: "Relative humidity now",
        icon: "assets/humidity.svg",
        about: "Relative humidity for the hour running now; for another day, the average. Detailed adds the day's ↑ highest and ↓ lowest.",
    },
    Spec {
        kind: Kind::Sun,
        id: "sun",
        name: "Sunrise & Sunset",
        tooltip: "Today's sunrise and sunset in a city",
        icon: "assets/horizon.svg",
        about: "↑ sunrise and ↓ sunset on the city's own clock and date. Detailed adds the time between them.",
    },
];

/// The form has no links, so the addresses are written out.
fn credit_form(form: &mut Form) {
    form.section("Credits");
    form.note("Weather data by Open-Meteo.com: https://open-meteo.com/ • Licence CC BY 4.0: https://creativecommons.org/licenses/by/4.0/");
    form.note("Place names and coordinates by GeoNames, through Open-Meteo: https://www.geonames.org/ • CC BY 4.0, as above");
    form.note("Changed here: values are rounded and converted, hours are grouped into the city's days, conditions are simplified to four icons, place names are shortened.");
}

fn access_form(form: &mut Form) {
    form.section("Open-Meteo");
    form.choice("access", "Access")
        .option("free", "Free, for non-commercial use")
        .option("customer", "My own subscription")
        .default("free")
        .help("Free access has shared limits and no key. A key that fails is shown on the keys; the plugin never goes back to free access by itself.");
    form.secret("api_key", "API key")
        .visible_when("access", "customer")
        .help("From your Open-Meteo subscription. Sent only to Open-Meteo's customer servers.");
    form.number("refresh", "Refresh every (minutes)")
        .range(REFRESH)
        .default(DEFAULT_REFRESH)
        .help("For each place on a visible key, however many keys show it.");
    form.note("Open-Meteo receives the names you search for, the coordinates of the places on visible keys, rounded to about a kilometre, and your IP address.");
}

fn location_form(form: &mut Form, local: bool) {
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
        .help("Decimal degrees, ±90 and ±180, rounded to about a kilometre.");
    form.text("search", "Find a city")
        .visible_when("location", "city")
        .length(0..=80)
        .help("Type a name, or a name and its region or country: London, Ontario. Refresh the list, then select a result.");
    form.choice("city", "City")
        .dynamic()
        .visible_when("location", "city")
        .default(DEFAULT_CITY);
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
    access_form(form);
    credit_form(form);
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
        "Other views return after ten seconds. Refresh asks for new data at most once a minute.",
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
    credit_form(form);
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

/// What the forms' lists need. The SDK gives an action's `choices` neither a
/// key nor the shared state, so this is the one global of the plugin.
#[derive(Clone)]
struct Forms {
    finder: Arc<Finder>,
    live: Shared<Live>,
}

static FORMS: Mutex<Option<Forms>> = Mutex::new(None);

fn forms() -> Result<Forms, String> {
    let forms = FORMS.lock().unwrap_or_else(PoisonError::into_inner);
    forms.clone().ok_or("The plugin is still starting.".into())
}

fn choices(field: &str, s: &Settings, globals: &Globals) -> Result<Vec<Choice>, String> {
    if field != "city" {
        return Err("Unknown field".into());
    }
    if !globals.is_loaded() {
        return Err("The plugin is still starting. Try again.".into());
    }
    let choice = |place: &Place| Choice::new(place.value(), &place.name);
    let selected = Place::from_value(&s.city).map(|place| {
        // The value as saved, so that the form finds it.
        let value = Some(&s.city).filter(|city| !city.is_empty());
        Choice::new(value.unwrap_or(&place.value()), &place.name)
    });
    let query = s.search.trim();
    // One letter finds nothing at Open-Meteo.
    let found = if query.chars().nth(1).is_none() {
        Place::from_value(DEFAULT_CITY).into_iter().collect()
    } else {
        let access = globals.get::<Account>().access();
        forms()?.finder.find(query, &access)?
    };
    if found.is_empty() {
        return Err(
            "No city matches. Check the spelling, or put a region or country after a comma.".into(),
        );
    }
    let mut choices: Vec<Choice> = found.iter().map(choice).collect();
    if let Some(selected) = selected
        && !choices.iter().any(|choice| choice.value == selected.value)
    {
        choices.push(selected);
    }
    Ok(choices)
}

fn day_choices(local: &Settings, globals: &Globals) -> Result<Vec<Choice>, String> {
    let place = effective(local, &globals.get())
        .place
        .ok_or("Check the city or coordinates.")?;
    // Before the first answer: what the provider offers everywhere.
    let days = match forms()?.live.read(|live| live.days(place.location)) {
        0 => DAYS,
        days => days,
    };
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

fn resolve(s: &Settings) -> Option<Place> {
    if s.location == "point" {
        return Some(Place::new(weather::coordinates(&s.coordinates)?, ""));
    }
    Place::from_value(&s.city)
}

/// The key's own choices over the plugin's defaults.
struct Effective {
    place: Option<Place>,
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

/// Whether the key follows the plugin's defaults and those are not here yet.
fn waits_for_defaults<A: Action<Settings = Settings>>(key: &Key<A>) -> bool {
    let own = !matches!(key.settings().location.as_str(), "" | "inherit");
    !own && !key.globals().is_loaded()
}

impl<const K: usize> Weather<K> {
    fn draw(&self, key: &Key<Self>) {
        let local = key.settings();
        let Effective { place, units } = effective(&local, &key.globals().get());
        let (face, condition) = match place {
            _ if waits_for_defaults(key) => (message("...", "Loading"), None),
            Some(place) => key.shared::<Live>().read(|live| {
                let kind = SPECS[K].kind;
                let days = live.days(place.location);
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
                faces::face(&place, live, request)
            }),
            None => (no_location(), None),
        };
        let background = background(&local, condition);
        key.set_image(&display::render(&face, &local.layout, background));
    }

    /// Tells the service which place this key shows; flashes the key when
    /// there is none.
    fn follow(&self, key: &Key<Self>) -> Option<Place> {
        if waits_for_defaults(key) {
            return None;
        }
        let place = effective(&key.settings(), &key.globals().get()).place;
        if place.is_none() {
            eprintln!("Weather: check the city or coordinates");
            key.show_alert();
        }
        // A step of a Multi Action shows nothing, and Deckly never says when
        // it is gone.
        if !key.in_multi_action() {
            let event = Event::Want {
                key: key.context().to_owned(),
                location: place.as_ref().map(|place| place.location),
            };
            key.shared::<Live>().read(|live| live.send(event));
        }
        place
    }

    fn show(&mut self, view: View, key: &Key<Self>) {
        self.view = view;
        let stay = key.shared::<Live>().read(|live| live.preview);
        self.return_at = (view != View::Normal).then(|| Instant::now() + stay);
        if self.return_at.is_some() {
            key.every(stay);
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

fn message(value: &str, meaning: &'static str) -> Face {
    Face {
        value: value.into(),
        meaning,
        icon: include_str!("../assets/unknown.svg"),
        ..Default::default()
    }
}

fn no_location() -> Face {
    Face {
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
        self.follow(key);
    }

    fn key_disappear(&mut self, key: &Key<Self>) {
        let event = Event::Want {
            key: key.context().to_owned(),
            location: None,
        };
        key.shared::<Live>().read(|live| live.send(event));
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
        let Some(place) = self.follow(key) else {
            return;
        };
        let live = key.shared::<Live>();
        if press == "refresh" {
            self.show(View::Normal, key);
            let key = key.clone();
            let event = Event::Refresh {
                location: place.location,
                reply: Box::new(move |worked| {
                    if worked {
                        key.show_ok();
                    } else {
                        key.show_alert();
                    }
                }),
            };
            live.read(|live| live.send(event));
            return;
        }
        let days = live.read(|live| live.days(place.location));
        if days == 0 {
            eprintln!("Weather: no readings for this key's place");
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
        self.follow(key);
    }

    fn global_settings_changed(&mut self, key: &Key<Self>) {
        let days = self.follow(key).map_or(0, |place| {
            key.shared::<Live>().read(|live| live.days(place.location))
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
            choices(field, s, globals)
        }
    }

    /// The SDK asks after every event and every change of the readings. The
    /// key is an image of our own, so there is no SDK face to return.
    fn face(&self, key: &Key<Self>) -> Option<deckly_sdk::prelude::Face> {
        self.draw(key);
        None
    }
}

fn plugin(setup: Setup, started: impl FnOnce(&Running, Forms) + Send + 'static) -> Plugin {
    let (events, inbox) = channel();
    let account = events.clone();
    let start = move |running: &Running| {
        let live = running.shared::<Live>();
        live.update(|live| {
            live.clock = setup.clock.clone();
            live.preview = setup.preview;
            live.service = Some(events.clone());
        });
        let limiter = Arc::new(Mutex::new(Limiter::default()));
        let (transport, clock) = (setup.transport.clone(), setup.clock.clone());
        let forms = Forms {
            finder: Arc::new(Finder::new(transport, clock, limiter.clone())),
            live: live.clone(),
        };
        started(running, forms);
        let service = Service::new(setup, live, events, limiter);
        let thread = std::thread::Builder::new().name("weather-service".into());
        if let Err(e) = thread.spawn(move || service.run(inbox)) {
            eprintln!("Weather: cannot start: {e}");
        }
    };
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
        .on_choices(|field, g| choices(field, &g.get::<Settings>(), g))
        .on_global_settings(move |globals| {
            let settings = globals.get::<Account>();
            let _ = account.send(Event::Account {
                access: settings.access(),
                interval: settings.interval(),
            });
        })
        .on_start(start)
}

fn main() {
    let setup = Setup {
        transport: Arc::new(Http::new()),
        clock: Arc::new(Timestamp::now),
        cache: cache::path(),
        random: service::random,
        preview: Duration::from_secs(10),
    };
    let started = |_: &Running, forms| {
        *FORMS.lock().unwrap_or_else(PoisonError::into_inner) = Some(forms);
    };
    plugin(setup, started).run_or_exit()
}

#[cfg(test)]
mod tests;
