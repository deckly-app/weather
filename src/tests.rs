use super::*;
use crate::weather::{Condition, Daylight, Demo, Forecast, Hour};
use deckly_sdk::testing::Harness;
use jiff::{Timestamp, ToSpan, tz::TimeZone};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use serde_json::json;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(3);

#[test]
fn search_disambiguates_places_in_both_forms() {
    let mut deck = Harness::start(plugin());
    deck.set_globals(json!({"search":"LONDON"}));
    let cities = deck.plugin_choices("city", WAIT).unwrap();
    assert_eq!(cities.len(), 2);
    assert_eq!(cities[0].label, "London, England, United Kingdom");
    assert_eq!(cities[1].label, "London, Ontario, Canada");
    assert_ne!(cities[0].value, cities[1].value);
    deck.place("k", "current", json!({"search":"ont can"}));
    assert_eq!(deck.choices("k", "city", WAIT).unwrap(), cities[1..]);
    deck.finish().unwrap();
}

fn image(deck: &Harness, id: &str) -> String {
    use deckly_sdk::protocol::PluginMessage;
    deck.wait_for(WAIT, |sent| match &sent.message {
        PluginMessage::SetImage { context, .. } if context == id => {
            String::from_utf8(sent.blob.clone()?).ok()
        }
        _ => None,
    })
    .expect("key should send an SVG")
}

#[test]
fn standard_shows_demo_conditions_and_respects_independent_overrides() {
    let mut deck = Harness::start(plugin());
    deck.set_globals(json!({"city":"syd","temperature":"f"}));
    deck.appear("home", "current", json!({}));
    assert!(image(&deck, "home").contains("DEMO SYD 86°F Sun"));
    deck.appear(
        "away",
        "current",
        json!({"location":"city","city":"ond","temperature":"c"}),
    );
    assert!(image(&deck, "away").contains("DEMO ONT -5°C Snow"));
    deck.set_globals(json!({"city":"lon","temperature":"c"}));
    assert!(image(&deck, "home").contains("DEMO LON 12°C Rain"));
    deck.change_settings(
        "away",
        json!({"location":"city","city":"ond","temperature":"f"}),
    );
    assert!(image(&deck, "away").contains("DEMO ONT 23°F Snow"));
    deck.finish().unwrap();
}

#[test]
fn coordinates_pick_nearest_fixture_and_invalid_entries_replace_old_readings() {
    let mut deck = Harness::start(plugin());
    deck.set_globals(json!({"location":"point","coordinates":" -33.9, 151.2 "}));
    deck.appear("k", "current", json!({}));
    assert!(image(&deck, "k").contains("DEMO SYD 30°C"));
    deck.change_settings("k", json!({"location":"point","coordinates":"43,-81"}));
    assert!(image(&deck, "k").contains("DEMO ONT -5°C"));
    for input in ["91,0", "0,181", "NaN,0", "0", "0,0,0"] {
        deck.change_settings("k", json!({"location":"point","coordinates":input}));
        assert!(image(&deck, "k").contains("Check location"));
        deck.change_settings("k", json!({"location":"inherit","city":"lon"}));
        assert!(image(&deck, "k").contains("DEMO SYD"));
    }
    deck.finish().unwrap();
}

fn render(svg: &str) -> Pixmap {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
    let mut tile = Pixmap::new(72, 72).unwrap();
    resvg::render(&tree, Transform::from_scale(0.5, 0.5), &mut tile.as_mut());
    tile
}

const LAYOUTS: [&str; 3] = ["minimal", "standard", "detailed"];

/// Illustrative wallpapers, 240 × 560: dusk, bright and busy.
const WALLPAPERS: [&str; 3] = [
    r##"<linearGradient id="g" x2="0" y2="1"><stop stop-color="#1a1440"/><stop offset=".6" stop-color="#a8446b"/><stop offset="1" stop-color="#f0a35e"/></linearGradient><rect width="240" height="560" fill="url(#g)"/><path d="M0 420L60 330 110 400 170 300 240 410V560H0Z" fill="#241a3d"/>"##,
    r##"<linearGradient id="g" x2="0" y2="1"><stop stop-color="#bfe6ff"/><stop offset="1" stop-color="#fffbe8"/></linearGradient><rect width="240" height="560" fill="url(#g)"/><circle cx="180" cy="70" r="46" fill="#fff"/><path d="M0 380Q70 300 130 370T240 340V560H0Z" fill="#cdeab8"/>"##,
    r##"<pattern id="g" width="48" height="48" patternUnits="userSpaceOnUse"><path d="M0 0H48V48H0Z" fill="#e4572e"/><path d="M0 0L48 48H0Z" fill="#17bebb"/><circle cx="34" cy="14" r="9" fill="#ffc914"/><path d="M0 40H48" stroke="#fff" stroke-width="5"/></pattern><rect width="240" height="560" fill="url(#g)"/>"##,
];

/// Every face at the 72 × 72 pixels of a Stream Deck MK.2 key. Set
/// WEATHER_PREVIEW to a path to look at them.
#[test]
fn compare_device_size_layouts() {
    let mut deck = Harness::start(plugin());
    let mut sheet = Pixmap::new(4 * 248 - 8, 560).unwrap();
    let mut put = |tile: &Pixmap, x: i32, y: i32| {
        let paint = Default::default();
        sheet.draw_pixmap(x, y, tile.as_ref(), &paint, Transform::identity(), None);
    };
    let faces = ALL.map(|action| {
        LAYOUTS.map(|layout| {
            deck.appear("k", action, json!({"layout":layout}));
            let tile = render(&image(&deck, "k"));
            deck.disappear("k");
            let edge = |i: u32| [i % 72, i / 72].iter().any(|n| matches!(n, 0 | 71));
            let cut = (0..)
                .zip(tile.pixels())
                .any(|(i, p)| edge(i) && p.alpha() > 0);
            assert!(!cut, "{action} {layout} runs off the key");
            assert!(tile.pixels().iter().filter(|p| p.red() > 200).count() > 60);
            tile
        })
    });
    for (panel, wallpaper) in (0..).zip(WALLPAPERS) {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="560">{wallpaper}</svg>"#
        );
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).unwrap();
        let mut back = Pixmap::new(240, 560).unwrap();
        resvg::render(&tree, Transform::identity(), &mut back.as_mut());
        put(&back, panel * 248, 0);
        for (row, tiles) in (0..).zip(&faces) {
            assert!(tiles[0] != tiles[1] && tiles[1] != tiles[2] && tiles[0] != tiles[2]);
            for (column, tile) in (0..).zip(tiles) {
                put(tile, panel * 248 + column * 80 + 4, row * 80 + 4);
            }
        }
    }
    let mut plain = Pixmap::new(240, 560).unwrap();
    plain.fill(resvg::tiny_skia::Color::from_rgba8(96, 96, 96, 255));
    put(&plain, 3 * 248, 0);
    // The last panel, one row each: dynamic, light and dark custom colours,
    // gaps, a wrong location, other days and 12-hour clocks.
    let extra = [
        ("current", json!({"city":"syd","background":"dynamic"})),
        ("current", json!({"city":"lon","background":"dynamic"})),
        ("current", json!({"city":"ond","background":"dynamic"})),
        ("forecast", json!({"day":"1","background":"dynamic"})),
        (
            "forecast",
            json!({"city":"lyr","day":"2","background":"dynamic"}),
        ),
        ("sun", json!({"city":"lyr","background":"dynamic"})),
        ("wind", json!({"background":"custom","color":"#ffffff"})),
        ("rain", json!({"background":"custom","color":"#ffd84d"})),
        (
            "temperature",
            json!({"background":"custom","color":"#5a1846"}),
        ),
        ("wind", json!({"city":"lyr"})),
        ("humidity", json!({"city":"lyr","layout":"detailed"})),
        (
            "forecast",
            json!({"city":"lyr","day":"6","layout":"minimal"}),
        ),
        ("current", json!({"city":"gone"})),
        (
            "sun",
            json!({"city":"gone","background":"custom","color":"#ffffff"}),
        ),
        ("rain", json!({"city":"gone","background":"dynamic"})),
        (
            "forecast",
            json!({"city":"ond","day":"2","layout":"minimal"}),
        ),
        (
            "forecast",
            json!({"city":"ond","day":"2","temperature":"f"}),
        ),
        (
            "forecast",
            json!({"city":"ond","day":"2","layout":"detailed"}),
        ),
        ("sun", json!({"city":"ond","clock":"12","layout":"minimal"})),
        ("sun", json!({"city":"ond","clock":"12"})),
        (
            "sun",
            json!({"city":"ond","clock":"12","layout":"detailed"}),
        ),
    ];
    for (i, (action, mut settings)) in (0..).zip(extra) {
        settings["location"] = "city".into();
        deck.appear("k", action, settings);
        let tile = render(&image(&deck, "k"));
        deck.disappear("k");
        put(&tile, 3 * 248 + i % 3 * 80 + 4, i / 3 * 80 + 4);
    }
    deck.finish().unwrap();
    if let Some(path) = std::env::var_os("WEATHER_PREVIEW") {
        sheet.save_png(path).unwrap();
    }
}

#[test]
fn detailed_rounds_temperature_and_wind_with_independent_unit_choices() {
    let mut deck = Harness::start(plugin());
    deck.set_globals(json!({"temperature":"f","wind":"mph"}));
    deck.appear("k", "current", json!({"layout":"detailed"}));
    assert!(image(&deck, "k").contains("DEMO LON 54°F Rain 11 MPH"));
    deck.change_settings("k", json!({"layout":"detailed","wind":"kmh"}));
    assert!(image(&deck, "k").contains("DEMO LON 54°F Rain 18 KM/H"));
    deck.change_settings("k", json!({"layout":"detailed","temperature":"c"}));
    assert!(image(&deck, "k").contains("DEMO LON 12°C Rain 11 MPH"));
    deck.finish().unwrap();
}

#[test]
fn faces_and_errors_are_transparent_until_a_background_is_chosen() {
    let mut deck = Harness::start(plugin());
    let alpha = |svg: &str| {
        let tile = render(svg);
        let clear = tile.pixels().iter().filter(|p| p.alpha() == 0).count();
        (tile.pixel(0, 0).unwrap().alpha(), clear)
    };
    deck.appear("k", "current", json!({}));
    let (corner, clear) = alpha(&image(&deck, "k"));
    assert_eq!(corner, 0);
    assert!(clear > 72 * 72 / 3, "only {clear} clear pixels");

    let broken = json!({"location":"point","coordinates":"nowhere"});
    deck.change_settings("k", broken);
    let error = image(&deck, "k");
    assert!(error.contains("Check location"));
    let (corner, clear) = alpha(&error);
    assert_eq!(corner, 0);
    assert!(clear > 72 * 72 / 3, "only {clear} clear pixels");
    deck.finish().unwrap();
}

#[test]
fn dynamic_background_follows_the_weather_and_custom_uses_the_chosen_colour() {
    let mut deck = Harness::start(plugin());
    let mut seen = Vec::new();
    for city in ["lon", "ond", "syd"] {
        let settings = json!({"location":"city","city":city,"background":"dynamic"});
        deck.appear(city, "current", settings);
        let corner = render(&image(&deck, city)).pixel(0, 0).unwrap();
        assert_eq!(corner.alpha(), 255);
        assert!(
            !seen.contains(&corner),
            "{city} looks like another condition"
        );
        seen.push(corner);
    }
    let custom = |colour| json!({"background":"custom","color":colour});
    deck.appear("k", "current", custom("#ff0000"));
    let corner = render(&image(&deck, "k")).pixel(0, 0).unwrap();
    assert_eq!((corner.red(), corner.green(), corner.blue()), (255, 0, 0));

    // White lettering would vanish on white.
    deck.change_settings("k", custom("#ffffff"));
    let tile = render(&image(&deck, "k"));
    assert!(tile.pixels().iter().filter(|p| p.green() < 90).count() > 60);

    // Settings can come from an imported profile, not only the picker.
    deck.change_settings("k", custom("\"/><script/>"));
    let svg = image(&deck, "k");
    assert!(!svg.contains("script"));
    assert_eq!(render(&svg).pixel(0, 0).unwrap().alpha(), 255);
    deck.finish().unwrap();
}

const ALL: [&str; 7] = [
    "current",
    "forecast",
    "temperature",
    "rain",
    "wind",
    "humidity",
    "sun",
];

#[test]
fn seven_actions_say_what_they_show_for_the_same_city() {
    let mut deck = Harness::start(plugin());
    let ids: Vec<_> = deck.manifest().actions.iter().map(|a| &a.id).collect();
    assert_eq!(
        ids,
        ALL.map(|id| format!("com.deckly.weather.{id}"))
            .iter()
            .collect::<Vec<_>>()
    );
    for (id, standard, detail) in [
        ("current", "12°C Rain", "18 KM/H"),
        ("forecast", "TODAY ↑13°C ↓7°C Rain", "RAIN 85%"),
        ("temperature", "NOW TEMP 12°C", "↑13 ↓7"),
        ("rain", "TODAY RAIN 80%", "AT 23:00"),
        ("wind", "NOW KM/H 18", "FROM SW"),
        ("humidity", "NOW HUMID 88%", "↑90 ↓78"),
        ("sun", "TODAY ↑08:00 ↓16:17", "8H 17M"),
    ] {
        deck.appear(id, id, json!({}));
        let title = format!("<title>DEMO LON {standard}</title>");
        assert!(image(&deck, id).contains(&title), "{id}");
        deck.change_settings(id, json!({"layout":"detailed"}));
        let title = format!("<title>DEMO LON {standard} {detail}</title>");
        assert!(image(&deck, id).contains(&title), "{id} detailed");
    }
    deck.finish().unwrap();
}

#[test]
fn units_clock_and_rain_period_follow_globals_until_a_key_overrides_them() {
    let mut deck = Harness::start(plugin());
    deck.set_globals(json!({"city":"syd","temperature":"f","wind":"mph","clock":"12"}));
    for (id, action, settings, shown) in [
        ("a", "forecast", json!({"day":"1"}), "SYD FRI ↑77°F ↓68°F"),
        (
            "b",
            "forecast",
            json!({"temperature":"c"}),
            "SYD TODAY ↑33°C ↓22°C",
        ),
        ("c", "wind", json!({}), "SYD NOW MPH 7"),
        ("d", "wind", json!({"wind":"kmh"}), "SYD NOW KM/H 11"),
        ("e", "sun", json!({}), "SYD TODAY ↑5:59AM ↓8:08PM"),
        ("f", "sun", json!({"clock":"24"}), "SYD TODAY ↑05:59 ↓20:08"),
        (
            "g",
            "sun",
            json!({"location":"city","city":"lon"}),
            "LON TODAY ↑8:00AM ↓4:17PM",
        ),
        // 10:30 in Sydney: the hour from 10 to 11.
        (
            "h",
            "rain",
            json!({"period":"hour","layout":"detailed"}),
            "SYD 1 HR RAIN 2% TO 11AM",
        ),
    ] {
        deck.appear(id, action, settings);
        let svg = image(&deck, id);
        assert!(
            svg.contains(&format!("DEMO {shown}")),
            "{shown}: {svg:.200}"
        );
    }
    deck.finish().unwrap();
}

/// A deck whose every city has this forecast, and the way to change it.
fn controlled(demo: Demo) -> (Harness, Shared<Demo>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let deck = Harness::start(plugin().on_start(move |plugin| {
        plugin.shared::<Demo>().set(demo);
        tx.send(plugin.shared::<Demo>()).unwrap();
    }));
    (deck, rx.recv().unwrap())
}

fn at(time: &str) -> Timestamp {
    time.parse().unwrap()
}

/// Hourly readings of 10°, 10 km/h, 10 % from `start`, then `edit`.
fn london(zone: &str, start: &str, count: i64, edit: impl Fn(&mut Hour)) -> Forecast {
    let hours = (0..count).map(|i| {
        let mut hour = Hour {
            at: at(start) + i.hours(),
            celsius: Some(10.),
            rain: Some(10),
            wind_kmh: Some(10.),
            wind_from: Some(0.),
            humidity: Some(10),
            condition: Some(Condition::Cloud),
        };
        edit(&mut hour);
        hour
    });
    Forecast {
        zone: TimeZone::get(zone).unwrap(),
        hours: hours.collect(),
        sun: Vec::new(),
    }
}

fn demo(now: &str, forecast: Forecast) -> Demo {
    Demo {
        now: at(now),
        places: [("lon", forecast)].into(),
    }
}

#[test]
fn today_changes_at_the_citys_midnight() {
    // Start at midnight on January 14 in Sydney (13:00 UTC the day before).
    let forecast = london("Australia/Sydney", "2026-01-13T13:00Z", 72, |hour| {
        if hour.at == at("2026-01-14T12:00Z") {
            hour.celsius = Some(1.);
            hour.rain = Some(70);
        } else if hour.at == at("2026-01-14T13:00Z") {
            hour.celsius = Some(25.);
            hour.wind_kmh = Some(40.);
        }
    });
    let (mut deck, shared) = controlled(demo("2026-01-14T12:59:59Z", forecast));
    deck.appear("k", "forecast", json!({"layout":"detailed"}));
    assert!(image(&deck, "k").contains("LON TODAY ↑10°C ↓1°C Cloud RAIN 70%"));
    deck.appear("next", "forecast", json!({"day":"1"}));
    assert!(image(&deck, "next").contains("LON THU ↑25°C ↓10°C"));

    shared.update(|demo| demo.now = at("2026-01-14T13:00Z"));
    assert!(image(&deck, "k").contains("LON TODAY ↑25°C ↓10°C Cloud RAIN 10%"));
    deck.finish().unwrap();
}

#[test]
fn a_day_with_a_clock_change_keeps_its_last_hour() {
    // Toronto leaves daylight time on Sunday 1 November 2026: that day has
    // 25 hours and ends at 05:00 UTC.
    let forecast = london("America/Toronto", "2026-11-01T04:00Z", 49, |hour| {
        if hour.at == at("2026-11-02T04:00Z") {
            hour.celsius = Some(-3.);
        }
    });
    let (mut deck, _shared) = controlled(demo("2026-11-01T12:00Z", forecast));
    deck.appear("today", "forecast", json!({}));
    assert!(image(&deck, "today").contains("LON TODAY ↑10°C ↓-3°C"));
    deck.appear("monday", "forecast", json!({"day":"1"}));
    assert!(image(&deck, "monday").contains("LON MON ↑10°C ↓10°C"));
    deck.finish().unwrap();
}

#[test]
fn toronto_fixtures_have_one_reading_per_real_hour_on_clock_change_days() {
    // Toronto starts these local dates at 05:00 and 04:00 UTC respectively.
    for (date, start, hours) in [
        ("2026-03-08", "2026-03-08T05:00Z", 23),
        ("2026-11-01", "2026-11-01T04:00Z", 25),
    ] {
        let date = date.parse::<jiff::civil::Date>().unwrap();
        let start = at(start);
        let demo = fixtures::demo_at(start + 12.hours()).unwrap();
        let toronto = &demo.places["ond"];
        let actual: Vec<_> = toronto
            .hours
            .iter()
            .filter(|hour| toronto.local(hour.at).date() == date)
            .map(|hour| hour.at)
            .collect();
        let expected: Vec<_> = (0..hours).map(|h| start + h.hours()).collect();
        assert_eq!(actual, expected, "Toronto {date}");
    }
}

#[test]
fn rain_today_counts_only_the_hours_left() {
    let forecast = london("Europe/London", "2026-01-14T00:00Z", 48, |hour| {
        if hour.at == at("2026-01-14T09:00Z") {
            hour.rain = Some(90);
        } else if hour.at == at("2026-01-14T20:00Z") {
            hour.rain = Some(35);
        }
    });
    let (mut deck, shared) = controlled(demo("2026-01-14T09:59Z", forecast));
    deck.appear("k", "rain", json!({"layout":"detailed"}));
    assert!(image(&deck, "k").contains("TODAY RAIN 90% AT 09:00"));
    shared.update(|demo| demo.now = at("2026-01-14T10:00Z"));
    assert!(image(&deck, "k").contains("TODAY RAIN 35% AT 20:00"));
    deck.finish().unwrap();
}

#[test]
fn absent_readings_say_no_data_and_never_zero() {
    let forecast = london("Europe/London", "2026-01-14T00:00Z", 24, |hour| {
        *hour = Hour {
            at: hour.at,
            ..Default::default()
        }
    });
    let (mut deck, shared) = controlled(demo("2026-01-14T09:30Z", forecast));
    for id in ALL {
        deck.appear(id, id, json!({"layout":"detailed"}));
        let svg = image(&deck, id);
        assert!(svg.contains("--"), "{id}");
        assert!(svg.contains("No data"), "{id}");
        assert!(!svg.contains("NaN") && !svg.contains("0%"), "{id}");
    }
    // A city with no forecast at all looks the same.
    shared.update(|demo| demo.places.clear());
    deck.appear("k", "wind", json!({}));
    assert!(image(&deck, "k").contains("LON NOW KM/H -- No data"));
    deck.finish().unwrap();
}

#[test]
fn a_day_needs_contiguous_hourly_records_to_count_as_complete() {
    let now = at("2026-01-14T12:00Z");
    for gap in [24..47, 36..37] {
        let mut forecast = london("Europe/London", "2026-01-14T00:00Z", 72, |_| {});
        // Either only 23:00 is present on the second day, or just noon
        // is missing. Both are incomplete, even with a full third day.
        forecast.hours.drain(gap.clone());
        assert_eq!(forecast.days(now), 1, "missing indices {gap:?}");
        assert_eq!(forecast.day(now, 1).high, None, "missing indices {gap:?}");
        assert_eq!(forecast.day(now, 2).high, Some(10.));
    }
}

#[test]
fn a_gap_hides_one_reading_and_an_unfinished_day_is_not_forecast() {
    // Wednesday lacks its coldest hour; Friday ends at noon.
    let mut forecast = london("Europe/London", "2026-01-14T00:00Z", 60, |hour| {
        if hour.at == at("2026-01-14T04:00Z") {
            hour.celsius = None;
        }
    });
    forecast.sun = vec![("2026-01-15".parse().unwrap(), Daylight::PolarNight)];
    assert_eq!(forecast.day(at("2026-01-14T04:30Z"), 2).high, None);
    let (mut deck, _shared) = controlled(demo("2026-01-14T04:30Z", forecast));
    for (id, action, day, shown) in [
        ("a", "current", "0", "LON -- Cloud"),
        ("b", "forecast", "0", "LON TODAY ↑10°C ↓10°C"),
        ("c", "forecast", "2", "LON TODAY ↑10°C ↓10°C"),
        ("d", "sun", "0", "LON TODAY ↑-- ↓-- No data"),
    ] {
        deck.appear(id, action, json!({"day":day}));
        assert!(image(&deck, id).contains(shown), "{shown}");
    }
    deck.finish().unwrap();
}

/// What the key does next: `ok`, `alert`, or `image`.
fn next(deck: &Harness, wait: Duration) -> Option<&'static str> {
    use deckly_sdk::protocol::PluginMessage as Sent;
    deck.recv(wait).map(|sent| match sent.message {
        Sent::ShowOk { .. } => "ok",
        Sent::ShowAlert { .. } => "alert",
        Sent::SetImage { .. } => "image",
        _ => "other",
    })
}

const QUIET: Duration = Duration::from_millis(200);

#[test]
fn a_press_previews_tomorrow_or_the_other_unit_and_a_second_press_returns() {
    let mut deck = Harness::start(plugin());
    for (id, action, press, normal, pressed) in [
        // Current Weather previews without being told to.
        (
            "a",
            "current",
            "",
            "LON 12°C Rain",
            "LON THU ↑11°C ↓5°C Cloud",
        ),
        (
            "b",
            "wind",
            "preview",
            "LON NOW KM/H 18",
            "LON THU ↑11°C ↓5°C Cloud",
        ),
        ("c", "current", "unit", "LON 12°C Rain", "LON 54°F Rain"),
        (
            "d",
            "forecast",
            "unit",
            "LON TODAY ↑13°C",
            "LON TODAY ↑55°F",
        ),
    ] {
        deck.appear(id, action, json!({"press":press}));
        assert!(image(&deck, id).contains(normal), "{normal}");
        deck.press(id);
        assert!(image(&deck, id).contains(pressed), "{pressed}");
        deck.press(id);
        assert!(image(&deck, id).contains(normal), "{normal} again");
        // A look at another view is not a change of settings.
        assert_eq!(next(&deck, QUIET), None);
    }
    // Editing the key shows the edited key, not the preview left open.
    deck.press("a");
    assert!(image(&deck, "a").contains("THU"));
    deck.change_settings("a", json!({"temperature":"f"}));
    assert!(image(&deck, "a").contains("LON 54°F Rain"));
    deck.finish().unwrap();
}

#[test]
fn stepping_visits_every_available_local_day_and_wraps() {
    let mut deck = Harness::start(plugin());
    // Thursday already in Longyearbyen, with five days of readings.
    let settings = |day| json!({"location":"city","city":"lyr","press":"cycle","day":day});
    deck.appear("k", "temperature", settings("0"));
    assert!(image(&deck, "k").contains("LYR NOW TEMP -11°C"));
    for shown in [
        "FRI ↑-12°C",
        "SAT ↑-- ↓-- ",
        "SUN ↑-14°C",
        "MON ↑-10°C",
        "NOW TEMP -11°C",
    ] {
        deck.press("k");
        assert!(
            image(&deck, "k").contains(&format!("LYR {shown}")),
            "{shown}"
        );
    }
    // A forecast key starts from its own day.
    deck.appear("f", "forecast", settings("3"));
    assert!(image(&deck, "f").contains("LYR SUN"));
    for shown in ["MON", "TODAY", "FRI", "SAT", "SUN"] {
        deck.press("f");
        assert!(
            image(&deck, "f").contains(&format!("LYR {shown}")),
            "{shown}"
        );
    }
    deck.finish().unwrap();
}

#[test]
fn an_unavailable_forecast_day_returns_to_today_without_rewriting_settings() {
    let mut deck = Harness::start(plugin());
    deck.appear("cycle", "forecast", json!({"press":"cycle"}));
    assert!(image(&deck, "cycle").contains("LON TODAY"));
    for day in ["THU", "FRI", "SAT", "SUN", "MON"] {
        deck.press("cycle");
        assert!(image(&deck, "cycle").contains(&format!("LON {day}")));
    }

    deck.set_globals(json!({"city":"lyr"}));
    assert!(image(&deck, "cycle").contains("LYR TODAY ↑-9°C"));
    deck.press("cycle");
    assert!(image(&deck, "cycle").contains("LYR FRI ↑-12°C"));

    deck.appear("saved", "forecast", json!({"day":"5"}));
    assert!(image(&deck, "saved").contains("LYR TODAY ↑-9°C"));
    deck.set_globals(json!({"city":"lon"}));
    assert!(image(&deck, "saved").contains("LON MON ↑7°C"));
    deck.finish().unwrap();
}

#[test]
fn the_forecast_form_offers_days_for_the_effective_city() {
    let mut deck = Harness::start(plugin());
    deck.place("inherited", "forecast", json!({}));
    let days = |deck: &mut Harness, key| {
        deck.choices(key, "day", WAIT)
            .unwrap()
            .into_iter()
            .map(|choice| choice.value)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        days(&mut deck, "inherited"),
        ["0", "1", "2", "3", "4", "5", "6"]
    );

    deck.set_globals(json!({"city":"lyr"}));
    assert_eq!(days(&mut deck, "inherited"), ["0", "1", "2", "3", "4"]);
    deck.place(
        "override",
        "forecast",
        json!({"location":"point","coordinates":"51.5, -0.1"}),
    );
    assert_eq!(
        days(&mut deck, "override"),
        ["0", "1", "2", "3", "4", "5", "6"]
    );
    deck.finish().unwrap();
}

#[test]
fn refresh_confirms_failures_flash_and_do_nothing_is_silent() {
    let (mut deck, shared) = controlled(Demo::default());
    let mut act = |settings: serde_json::Value| {
        deck.appear("k", "humidity", settings);
        image(&deck, "k");
        while next(&deck, QUIET).is_some() {}
        deck.press("k");
        let answer = next(&deck, QUIET);
        assert_eq!(next(&deck, QUIET), None);
        deck.disappear("k");
        answer
    };
    assert_eq!(act(json!({})), Some("ok"));
    assert_eq!(act(json!({"press":"none"})), None);
    assert_eq!(act(json!({"location":"city","city":"gone"})), Some("alert"));
    shared.update(|demo| demo.places.clear());
    assert_eq!(act(json!({})), Some("alert"));
    assert_eq!(act(json!({"press":"cycle"})), Some("alert"));
    deck.finish().unwrap();
}

#[test]
fn another_view_returns_ten_seconds_after_the_last_press() {
    let mut deck = Harness::start(plugin());
    deck.appear("k", "rain", json!({"press":"cycle"}));
    assert!(image(&deck, "k").contains("TODAY RAIN 80%"));
    deck.press("k");
    assert!(image(&deck, "k").contains("THU RAIN 40%"));
    assert_eq!(next(&deck, Duration::from_secs(6)), None);
    // This press starts the ten seconds again.
    deck.press("k");
    let pressed = Instant::now();
    assert!(image(&deck, "k").contains("FRI RAIN 10%"));
    assert_eq!(next(&deck, Duration::from_secs(9)), None);
    assert!(image(&deck, "k").contains("TODAY RAIN 80%"));
    let waited = pressed.elapsed().as_secs_f32();
    assert!((9.9..11.).contains(&waited), "returned after {waited} s");
    // Once.
    assert_eq!(next(&deck, QUIET), None);
    deck.finish().unwrap();
}

#[test]
fn a_reappeared_key_gets_its_own_ten_second_preview() {
    let (mut deck, shared) = controlled(Demo::default());
    deck.appear("k", "current", json!({}));
    assert!(image(&deck, "k").contains("LON 12°C"));
    deck.press("k");
    assert!(image(&deck, "k").contains("LON THU"));

    // Stall a redraw just as output backpressure would. The input reader
    // queues the lifecycle events first, then the old timer queues its tick.
    shared.read(|_| {
        deck.appear("block", "current", json!({}));
        deck.disappear("k");
        deck.appear("k", "current", json!({}));
        deck.press("k");
        assert_eq!(next(&deck, Duration::from_millis(10_500)), None);
    });
    assert!(image(&deck, "k").contains("LON 12°C"));
    assert!(image(&deck, "k").contains("LON THU"));
    assert_eq!(next(&deck, QUIET), None, "old tick closed the new preview");
    assert_eq!(next(&deck, Duration::from_secs(9)), None);
    assert!(image(&deck, "k").contains("LON 12°C"));
    deck.finish().unwrap();
}

#[test]
fn forms_offer_the_documented_defaults() {
    let deck = Harness::start(plugin());
    for id in ALL {
        let form = serde_json::to_value(deck.form(id).unwrap()).unwrap();
        let fields = form["fields"].as_array().unwrap();
        let field = |key: &str| fields.iter().find(|f| f["key"] == key);
        let default = |key: &str| field(key).unwrap()["default"].clone();
        let press = if id == "current" {
            "preview"
        } else {
            "refresh"
        };
        assert_eq!(default("press"), press, "{id}");
        assert_eq!(default("layout"), "standard", "{id}");
        assert_eq!(default("background"), "transparent", "{id}");
        assert_eq!(default("location"), "inherit", "{id}");
        assert_eq!(field("day").is_some(), id == "forecast");
        if let Some(day) = field("day") {
            assert_eq!(day["dynamic"], true);
            assert_eq!(day["default"], "0");
        }
        assert!(form.to_string().contains("synthetic"), "{id}");
    }
    deck.finish().unwrap();
}
