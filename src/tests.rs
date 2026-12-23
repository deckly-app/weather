use super::*;
use deckly_sdk::testing::Harness;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use serde_json::json;
use std::time::Duration;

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

#[test]
fn compare_device_size_layouts() {
    let mut deck = Harness::start(plugin());
    let mut sheet = Pixmap::new(3 * 80, 3 * 80).unwrap();
    for (row, city) in ["lon", "ond", "syd"].iter().enumerate() {
        deck.set_globals(json!({"city":city}));
        let mut tiles = Vec::new();
        for (column, layout) in ["minimal", "standard", "detailed"].iter().enumerate() {
            let id = format!("{row}-{column}");
            deck.appear(&id, "current", json!({"layout":layout}));
            let svg = image(&deck, &id);
            let tile = render(&svg);
            assert!(tile.pixels().iter().filter(|p| p.red() > 200).count() > 60);
            assert!(!tiles.contains(&tile), "duplicate layout: {layout}");
            sheet.draw_pixmap(
                column as i32 * 80 + 4,
                row as i32 * 80 + 4,
                tile.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
            tiles.push(tile);
            deck.disappear(&id);
        }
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
