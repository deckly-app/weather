use deckly_sdk::prelude::*;

mod display;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Settings {
    location: String,
    coordinates: String,
    search: String,
    city: String,
    temperature: String,
    wind: String,
    layout: String,
}

struct City {
    id: &'static str,
    name: &'static str,
    code: &'static str,
    point: (f64, f64),
    celsius: i32,
    wind_kmh: i32,
    condition: &'static str,
    icon: &'static str,
}

const CITIES: &[City] = &[
    City {
        id: "lon",
        point: (51.51, -0.13),
        name: "London, England, United Kingdom",
        code: "LON",
        celsius: 12,
        wind_kmh: 18,
        condition: "Rain",
        icon: include_str!("../assets/rain.svg"),
    },
    City {
        id: "ond",
        point: (42.98, -81.25),
        name: "London, Ontario, Canada",
        code: "ONT",
        celsius: -5,
        wind_kmh: 24,
        condition: "Snow",
        icon: include_str!("../assets/snow.svg"),
    },
    City {
        id: "syd",
        point: (-33.87, 151.21),
        name: "Sydney, New South Wales, Australia",
        code: "SYD",
        celsius: 30,
        wind_kmh: 11,
        condition: "Sun",
        icon: include_str!("../assets/sun.svg"),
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
    let mut unit = form.choice("temperature", "Temperature");
    if local {
        unit = unit.option("inherit", "Weather default");
    }
    unit.option("c", "Celsius")
        .option("f", "Fahrenheit")
        .default(if local { "inherit" } else { "c" });
    let mut wind = form.choice("wind", "Wind speed");
    if local {
        wind = wind
            .option("inherit", "Weather default")
            .visible_when("layout", "detailed");
    }
    wind.option("kmh", "km/h")
        .option("mph", "mph")
        .default(if local { "inherit" } else { "kmh" });
}

fn choices(field: &str, s: &Settings) -> Result<Vec<Choice>, String> {
    if field != "city" {
        return Err("Unknown field".into());
    }
    let query = s.search.to_ascii_lowercase();
    let matches: Vec<_> = CITIES
        .iter()
        .filter(|city| {
            let name = city.name.to_ascii_lowercase();
            query.split([',', ' ']).all(|word| name.contains(word))
        })
        .map(|city| Choice::new(city.id, city.name))
        .collect();
    if matches.is_empty() {
        Err("No fixture matches. Clear the search to see all cities.".into())
    } else {
        Ok(matches)
    }
}

#[derive(Default)]
struct Current;

fn resolve(s: &Settings) -> Option<&'static City> {
    if s.location != "point" {
        let id = if s.city.is_empty() { "lon" } else { &s.city };
        return CITIES.iter().find(|city| city.id == id);
    }
    let (lat, lon) = s.coordinates.split_once(',')?;
    let lat = lat.trim().parse::<f64>().ok()?;
    let lon = lon.trim().parse::<f64>().ok()?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    // Maximize the unit sphere dot product to minimize great-circle distance.
    let similarity = |city: &City| {
        let (y, x) = city.point;
        lat.to_radians().sin() * y.to_radians().sin()
            + lat.to_radians().cos() * y.to_radians().cos() * (lon - x).to_radians().cos()
    };
    CITIES
        .iter()
        .max_by(|a, b| similarity(a).total_cmp(&similarity(b)))
}

fn draw(key: &Key<Current>) {
    let global = key.globals().get::<Settings>();
    let local = key.settings();
    let location = match local.location.as_str() {
        "" | "inherit" => &global,
        _ => &local,
    };
    let unit = match local.temperature.as_str() {
        "c" | "f" => &local.temperature,
        _ => &global.temperature,
    };
    let wind = match local.wind.as_str() {
        "kmh" | "mph" => &local.wind,
        _ => &global.wind,
    };
    if let Some(city) = resolve(location) {
        key.set_image(&display::render(
            city,
            unit == "f",
            wind == "mph",
            &local.layout,
        ));
    } else {
        eprintln!("Weather: check the fixture city or coordinates");
        key.set_image(&display::invalid_location());
        key.show_alert();
    }
}

impl Action for Current {
    const ID: &'static str = "current";
    const NAME: &'static str = "Current Weather";
    const TOOLTIP: &'static str = "Synthetic current conditions • offline demo";
    const ICON: &'static str = "assets/plugin.svg";
    type Settings = Settings;

    fn key_appear(&mut self, key: &Key<Self>) {
        draw(key)
    }

    fn settings_changed(&mut self, key: &Key<Self>) {
        draw(key)
    }

    fn global_settings_changed(&mut self, key: &Key<Self>) {
        draw(key)
    }

    fn form(form: &mut Form) {
        form.choice("layout", "Layout")
            .option("minimal", "Minimal")
            .option("standard", "Standard")
            .option("detailed", "Detailed")
            .default("standard");
        location_form(form, true);
    }

    fn choices(field: &str, s: &Settings, _: &Globals) -> Result<Vec<Choice>, String> {
        choices(field, s)
    }
}

fn plugin() -> Plugin {
    Plugin::new("com.deckly.weather", "Weather")
        .version(env!("CARGO_PKG_VERSION"))
        .author("Deckly")
        .license("MIT")
        .category("Utilities")
        .description(env!("CARGO_PKG_DESCRIPTION"))
        .action::<Current>()
        .icon("assets/plugin.svg")
        .form(|form| location_form(form, false))
        .on_choices(|field, g| choices(field, &g.get::<Settings>()))
}

fn main() {
    plugin().run_or_exit()
}

#[cfg(test)]
mod tests;
