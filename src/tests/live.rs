//! Real answers' shape, synthetic values, a controlled clock and no network.

use super::*;
use crate::http::Http;
use crate::provider;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, MutexGuard};

const NOW: &str = "2026-01-14T12:00Z";

/// Eight days of hours in the provider's form, all with this temperature.
fn answer(now: Timestamp, zone: &str, celsius: f64) -> String {
    let zone = TimeZone::get(zone).unwrap();
    let local = now.to_zoned(zone.clone());
    let start = local.start_of_day().unwrap().timestamp().as_second();
    let times: Vec<i64> = (0..192).map(|h| start + h * 3600).collect();
    let days: Vec<i64> = (0..8).map(|d| start + d * 86_400).collect();
    let all = |value: f64| vec![value; times.len()];
    json!({
        "timezone": zone.iana_name().unwrap(),
        "utc_offset_seconds": local.offset().seconds(),
        "hourly": {
            "time": times,
            "temperature_2m": all(celsius),
            "relative_humidity_2m": all(50.),
            "precipitation_probability": all(20.),
            "weather_code": all(3.),
            "wind_speed_10m": all(10.),
            "wind_direction_10m": all(90.),
        },
        "daily": {
            "time": days,
            "sunrise": days.iter().map(|d| d + 8 * 3600).collect::<Vec<_>>(),
            "sunset": days.iter().map(|d| d + 17 * 3600).collect::<Vec<_>>(),
        },
    })
    .to_string()
}

#[derive(Clone, Debug, PartialEq)]
struct Call {
    endpoint: Endpoint,
    customer: bool,
    query: String,
}

#[derive(Default)]
struct Traffic {
    calls: Vec<Call>,
    /// The next answers; without one, the latitude is the temperature.
    failure: Option<Failure>,
    /// Requests for this latitude wait.
    held: Option<String>,
    now_waiting: usize,
    most_waiting: usize,
}

/// A provider in memory.
#[derive(Clone, Default)]
struct Net(Arc<(Mutex<Traffic>, Condvar)>);

impl Net {
    fn lock(&self) -> MutexGuard<'_, Traffic> {
        self.0.0.lock().unwrap()
    }

    fn fail(&self, failure: Option<Failure>) {
        self.lock().failure = failure;
    }

    fn hold(&self, latitude: Option<&str>) {
        self.lock().held = latitude.map(str::to_owned);
        self.0.1.notify_all();
    }

    fn calls(&self) -> usize {
        self.lock().calls.len()
    }

    /// Waits until this many requests were sent.
    fn wait_for(&self, calls: usize) {
        let traffic = self.lock();
        let done = self
            .0
            .1
            .wait_timeout_while(traffic, WAIT, |t| t.calls.len() < calls);
        assert_eq!(done.unwrap().0.calls.len(), calls);
    }
}

impl Transport for Net {
    fn get(
        &self,
        endpoint: Endpoint,
        access: &Access,
        query: &[(&str, String)],
        now: Timestamp,
    ) -> Result<String, Failure> {
        let mut traffic = self.lock();
        traffic.calls.push(Call {
            endpoint,
            customer: matches!(access, Access::Customer(_)),
            query: query.iter().map(|(k, v)| format!("{k}={v}&")).collect(),
        });
        traffic.now_waiting += 1;
        traffic.most_waiting = traffic.most_waiting.max(traffic.now_waiting);
        self.0.1.notify_all();
        let first = query[0].1.clone();
        let held = |t: &mut Traffic| t.held.as_ref() == Some(&first);
        let mut traffic = self.0.1.wait_while(traffic, held).unwrap();
        traffic.now_waiting -= 1;
        if let Some(failure) = traffic.failure {
            return Err(failure);
        }
        drop(traffic);
        match endpoint {
            Endpoint::Forecast => Ok(answer(now, "UTC", first.parse().unwrap())),
            Endpoint::Search if first == "Kaunas" => Ok(kaunas()),
            Endpoint::Search if first.contains("Kaunas") => Ok("{}".into()),
            Endpoint::Search => Ok(towns()),
        }
    }
}

fn towns() -> String {
    json!({"results": [
        {"name":"London","latitude":51.50853,"longitude":-0.12574,"admin1":"England","country":"United Kingdom","timezone":"Europe/London"},
        {"name":"London","latitude":42.98339,"longitude":-81.23304,"admin1":"Ontario","country":"Canada"},
        {"name":"London","latitude":42.98341,"longitude":-81.23301,"admin1":"Ontario","country":"Canada"},
        {"name":"Nowhere","latitude":420.0,"longitude":0.0},
        {"name":"Łódź","latitude":51.77,"longitude":19.47,"country":"Poland"},
    ], "generationtime_ms": 0.2})
    .to_string()
}

fn kaunas() -> String {
    json!({"results": [
        {"name":"Kaunas","latitude":54.9,"longitude":23.9,"admin1":"Kaunas","country":"Lithuania"},
        {"name":"Kaonasughu","latitude":-10.6,"longitude":161.9,"country":"Solomon Islands"},
    ]})
    .to_string()
}

struct Run {
    deck: Harness,
    forms: Forms,
    time: Time,
    passes: Receiver<()>,
    /// What each key shows now.
    screen: std::collections::HashMap<String, String>,
}

impl Run {
    fn new(transport: impl Transport + 'static, now: Timestamp, cache: Option<&Path>) -> Self {
        let mut time = Time::new(now);
        let (deck, forms, passes) = start(Setup {
            transport: Arc::new(transport),
            clock: time.clock(),
            cache: cache.map(Path::to_owned),
            random: || 0.,
            preview: PREVIEW,
        });
        time.1 = Some(forms.live.clone());
        Self {
            deck,
            forms,
            time,
            passes,
            screen: Default::default(),
        }
    }

    fn send(&self, event: Event) {
        self.forms.live.read(|live| live.send(event));
    }

    /// Waits until no request is on its way and none is due.
    fn settle(&mut self) {
        self.deck.plugin_button("pass");
        self.passes.recv_timeout(WAIT).expect("the plugin hangs");
        let (tx, rx) = channel();
        self.send(Event::Settled(tx));
        rx.recv_timeout(WAIT * 3).expect("the service hangs");
    }

    /// Lets time pass minute by minute, as a running computer would.
    fn minutes(&mut self, count: i64) {
        for _ in 0..count {
            self.time.pass(1);
            self.settle();
        }
    }

    /// Waits until the key shows this.
    fn shows(&mut self, key: &str, text: &str) -> String {
        self.shows_only(key, text, "nothing like this")
    }

    /// Waits until the key shows this without the other.
    fn shows_only(&mut self, key: &str, text: &str, without: &str) -> String {
        use deckly_sdk::protocol::PluginMessage;
        let deadline = Instant::now() + WAIT;
        loop {
            let svg = self.screen.get(key).map_or("", String::as_str);
            if svg.contains(text) && !svg.contains(without) {
                return svg.to_owned();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(sent) = self.deck.recv(left) else {
                let title = svg.split("title>").nth(1);
                panic!("{key} shows {title:?} instead of {text}");
            };
            if let PluginMessage::SetImage { context, .. } = sent.message {
                let svg = String::from_utf8(sent.blob.unwrap()).unwrap();
                self.screen.insert(context, svg);
            }
        }
    }
}

fn point(latitude: i32) -> serde_json::Value {
    json!({"location":"point","coordinates":format!("{latitude}, 5")})
}

/// A folder of this test's own, removed when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("weather-test-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("com.deckly.weather").join("forecasts.json")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn keys_of_one_place_share_one_request_and_one_cycle() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    net.hold(Some("7"));
    for (i, action) in ALL.iter().enumerate() {
        run.deck.appear(&format!("k{i}"), action, point(7));
    }
    // The same place by name, and by coordinates a few metres away.
    let city = json!({"location":"city","city":"7.00,5.00,Testville"});
    run.deck.appear("city", "current", city);
    let near = json!({"location":"point","coordinates":"7.001, 4.999"});
    run.deck.appear("near", "current", near);
    net.wait_for(1);
    net.hold(None);
    run.shows("city", "Testville 7°C");
    run.shows("near", "7.0 5.0 7°C");
    run.settle();
    assert_eq!(net.calls(), 1);
    run.minutes(14);
    assert_eq!(net.calls(), 1);
    run.minutes(1);
    assert_eq!(net.calls(), 2);
    // A day costs 96 requests.
    run.minutes(24 * 60 - 15);
    assert_eq!(net.calls(), 1 + 96);
    run.deck.finish().unwrap();
}

#[test]
fn the_request_holds_only_what_the_provider_needs() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    let exact = json!({"location":"point","coordinates":"52.520008, 13.404954"});
    run.deck.appear("k", "current", exact);
    run.settle();
    let call = net.lock().calls[0].clone();
    assert!(!call.customer);
    assert!(
        call.query
            .starts_with("latitude=52.52&longitude=13.4&hourly=")
    );
    let variables = call
        .query
        .split('&')
        .filter(|p| p.starts_with("hourly=") || p.starts_with("daily="));
    let variables: usize = variables.map(|p| p.split(',').count()).sum();
    assert!(
        variables <= 10,
        "{variables} variables are billed as more than one call"
    );
    run.deck.finish().unwrap();
}

#[test]
fn the_refresh_interval_is_a_setting_with_a_floor() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    run.deck.set_globals(json!({"refresh": 1}));
    run.deck.appear("k", "current", point(7));
    run.settle();
    run.minutes(9);
    assert_eq!(net.calls(), 1);
    run.minutes(1);
    assert_eq!(net.calls(), 2);
    run.deck.set_globals(json!({"refresh": 60}));
    run.deck.appear("again", "current", point(7));
    run.shows("again", "7°C");
    run.minutes(59);
    assert_eq!(net.calls(), 2);
    run.minutes(1);
    assert_eq!(net.calls(), 3);
    run.deck.finish().unwrap();
}

#[test]
fn places_no_visible_key_shows_are_not_requested() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    run.deck.appear("a", "current", point(1));
    run.deck.appear("b", "wind", point(1));
    run.shows("b", "Now");
    run.settle();
    run.deck.disappear("a");
    run.deck.change_settings("b", point(2));
    run.shows("b", "2.0 5.0 Now");
    run.settle();
    assert_eq!(net.calls(), 2);
    run.minutes(15);
    assert_eq!(net.calls(), 3, "only the second place is in use");
    assert!(net.lock().calls[2].query.starts_with("latitude=2&"));
    run.deck.disappear("b");
    // Once this appears, the key before it is gone.
    run.deck.appear(
        "none",
        "current",
        json!({"location":"point","coordinates":"?"}),
    );
    run.shows("none", "No city");
    run.minutes(120);
    assert_eq!(net.calls(), 3);
    // Back again: the old reading is there at once, with its age.
    run.deck.appear("a", "current", point(2));
    assert!(image(&run.deck, "a").contains("2°C Cloud 2 h old"));
    run.settle();
    assert_eq!(net.calls(), 4);
    run.deck.finish().unwrap();
}

#[test]
fn a_late_reply_cannot_replace_a_newly_selected_city() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    net.hold(Some("1"));
    run.deck.appear("k", "current", point(1));
    assert!(image(&run.deck, "k").contains("1.0 5.0 … Loading"));
    net.wait_for(1);
    run.deck.change_settings("k", point(2));
    run.shows("k", "2.0 5.0 2°C");
    net.hold(None);
    run.settle();
    // The late reading is there for whoever asks for it, but the key stays.
    assert_eq!(next(&run.deck, QUIET), None);
    run.deck.appear("other", "current", point(1));
    assert!(image(&run.deck, "other").contains("1.0 5.0 1°C"));
    run.settle();
    assert_eq!(net.calls(), 2);
    run.deck.finish().unwrap();
}

#[test]
fn old_readings_say_their_age_and_a_connection_brings_new_ones() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    run.deck.appear("k", "current", point(7));
    let fresh = run.shows("k", "7°C");
    assert!(!fresh.contains("old"));
    run.settle();
    net.fail(Some(Failure::Offline));
    run.minutes(29);
    assert_eq!(next(&run.deck, QUIET), None, "one failure is no news yet");
    run.minutes(1);
    run.shows("k", "7°C Cloud 30 min old");
    let before = net.calls();
    run.minutes(60);
    run.shows("k", "1 h old");
    let tries = net.calls() - before;
    assert!(
        (10..=30).contains(&tries),
        "{tries} tries in an hour offline"
    );
    run.time.pass(3 * 24 * 60);
    run.shows("k", "7°C Cloud 3 d old");
    // The forecast ends; nothing is made up after it.
    run.time.pass(6 * 24 * 60);
    run.shows("k", " – No data 9 d old");
    run.settle();
    net.fail(None);
    // Nobody presses anything.
    run.minutes(5);
    run.shows_only("k", "7°C", "old");
    run.deck.finish().unwrap();
}

#[test]
fn an_offline_restart_shows_saved_readings_with_their_age() {
    let folder = Folder::new("restart");
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), Some(&folder.file()));
    run.deck.appear("k", "temperature", point(7));
    run.shows("k", "7°C");
    run.settle();
    run.deck.finish().unwrap();
    let names: Vec<_> = std::fs::read_dir(folder.file().parent().unwrap())
        .unwrap()
        .collect();
    assert_eq!(names.len(), 1, "no temporary file is left");

    net.fail(Some(Failure::Offline));
    let later = at(NOW) + 2.hours();
    let mut run = Run::new(net.clone(), later, Some(&folder.file()));
    run.settle();
    run.deck.appear("k", "temperature", point(7));
    run.shows("k", "Now Temperature 7°C 2 h old");
    run.deck.appear("new", "temperature", point(8));
    run.shows("new", "8.0 5.0 Offline");
    run.settle();
    net.fail(None);
    run.minutes(5);
    run.shows_only("k", "7°C", "old");
    run.shows("new", "8°C");
    run.deck.finish().unwrap();

    // Minutes old: no request is due, and it is as good as this run's own.
    let calls = net.calls();
    let soon = later + 9.minutes();
    let mut run = Run::new(net.clone(), soon, Some(&folder.file()));
    run.settle();
    run.deck.appear("k", "temperature", point(7));
    assert!(!image(&run.deck, "k").contains("old"));
    run.settle();
    assert_eq!(net.calls(), calls);
    run.deck.finish().unwrap();
}

#[test]
fn a_damaged_cache_is_ignored_and_replaced() {
    let good = answer(at(NOW), "UTC", 7.);
    let place = |answer: &str, fetched: Timestamp| json!({"latitude":7.0,"longitude":5.0,"fetched":fetched.as_second(),"answer":answer});
    let past = at(NOW) - 1.hour();
    let file = |places: serde_json::Value| json!({"places":places}).to_string().into_bytes();
    for (i, content) in [
        Vec::new(),
        b"{\"places\":[{".to_vec(),
        vec![0xff; 100],
        vec![b' '; 5 * 1024 * 1024],
        file(json!([place("{}", past)])),
        file(json!([place(&good, at(NOW) + 24.hours())])),
        file(json!([place(&good, at(NOW) - (24 * 30).hours())])),
        file(json!([{"latitude":1e300,"longitude":5.0,"fetched":i64::MAX,"answer":""}])),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = Folder::new(&format!("damaged-{i}"));
        std::fs::create_dir_all(folder.file().parent().unwrap()).unwrap();
        std::fs::write(folder.file(), content).unwrap();
        let net = Net::default();
        let mut run = Run::new(net.clone(), at(NOW), Some(&folder.file()));
        run.settle();
        run.deck.appear("k", "current", point(7));
        let svg = run.shows("k", "7°C");
        assert!(!svg.contains("old"), "case {i} came from the file");
        run.settle();
        run.deck.finish().unwrap();
        let saved = std::fs::read_to_string(folder.file()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["places"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn the_cache_keeps_a_bounded_number_of_places() {
    let folder = Folder::new("bounded");
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), Some(&folder.file()));
    for latitude in 0..40 {
        run.deck.appear("k", "current", point(latitude));
        run.shows("k", &format!(">{latitude}.0 5.0 {latitude}°C"));
        run.minutes(1);
    }
    run.deck.finish().unwrap();
    let saved = std::fs::read_to_string(folder.file()).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let places = saved["places"].as_array().unwrap();
    assert_eq!(places.len(), cache::MAX_PLACES);
    assert!(places.iter().all(|p| p["latitude"].as_f64().unwrap() >= 8.));
    assert_eq!(
        run.forms.live.read(|live| live.readings.len()),
        cache::MAX_PLACES
    );
}

#[test]
fn a_request_limit_pauses_everything_for_as_long_as_asked() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    let hour = SignedDuration::from_hours(1);
    net.fail(Some(Failure::Limited(Some(hour))));
    run.deck.appear("a", "humidity", point(1));
    run.shows("a", "Limit Open-Meteo request limit reached");
    run.settle();
    net.fail(None);
    run.deck.appear("b", "humidity", point(2));
    run.shows("b", "Limit");
    run.time.pass(59);
    run.settle();
    // Neither a press nor a search gets around it.
    while next(&run.deck, QUIET).is_some() {}
    run.deck.press("a");
    assert_eq!(next(&run.deck, WAIT), Some("alert"));
    assert!(run.forms.finder.find("London", &Access::Free).is_err());
    run.settle();
    assert_eq!(net.calls(), 1);
    run.minutes(1);
    run.shows("a", "50%");
    run.shows("b", "50%");
    assert_eq!(net.calls(), 3);
    run.deck.finish().unwrap();
}

#[test]
fn many_places_wait_their_turn() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    for latitude in 0..30 {
        run.deck
            .appear(&format!("k{latitude}"), "current", point(latitude));
    }
    run.shows("k29", "Loading");
    run.settle();
    assert_eq!(net.calls(), 20, "a minute's worth");
    run.minutes(1);
    assert_eq!(net.calls(), 30);
    assert!(net.lock().most_waiting <= 2);
    run.deck.finish().unwrap();
}

#[test]
fn an_unusable_answer_for_one_place_leaves_the_others_alone() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    net.fail(Some(Failure::Malformed));
    run.deck.appear("bad", "current", point(1));
    run.shows("bad", "No data");
    run.settle();
    net.fail(None);
    run.deck.appear("good", "current", point(2));
    run.shows("good", "2°C");
    run.settle();
    assert_eq!(net.calls(), 2);
    run.minutes(1);
    run.shows("bad", "1°C");
    run.deck.finish().unwrap();
}

#[test]
fn refresh_confirms_failures_flash_and_do_nothing_is_silent() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    let time = run.time.clone();
    let mut act = |settings: serde_json::Value| {
        run.deck.appear("k", "humidity", settings);
        run.settle();
        while next(&run.deck, QUIET).is_some() {}
        run.deck.press("k");
        let mut answer = next(&run.deck, QUIET);
        while answer == Some("image") {
            answer = next(&run.deck, QUIET);
        }
        run.settle();
        run.deck.disappear("k");
        (answer, net.calls())
    };
    let with = |mut settings: serde_json::Value, press: &str| {
        settings["press"] = press.into();
        settings
    };
    // Just fetched: a press confirms that without another request.
    assert_eq!(act(point(1)), (Some("ok"), 1));
    time.pass(1);
    assert_eq!(act(point(1)), (Some("ok"), 2));
    assert_eq!(act(point(1)), (Some("ok"), 2));
    assert_eq!(act(with(point(1), "none")), (None, 2));
    let wrong = json!({"location":"point","coordinates":"gone"});
    assert_eq!(act(wrong), (Some("alert"), 2));
    net.fail(Some(Failure::Offline));
    time.pass(1);
    assert_eq!(act(point(1)), (Some("alert"), 3));
    assert_eq!(act(point(1)), (Some("alert"), 3), "not twice a minute");
    assert_eq!(act(with(point(3), "cycle")).0, Some("alert"));
    run.deck.finish().unwrap();
}

#[test]
fn a_multi_action_step_refreshes_once_and_starts_no_cycle() {
    use deckly_sdk::protocol::{HostMessage, KeyInfo};
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    let key = KeyInfo {
        context: "step".into(),
        action: run.deck.action_id("temperature"),
        device: "test-device".into(),
        column: 0,
        row: 0,
        state: None,
        settings: point(7),
        in_multi_action: true,
    };
    run.deck.send(&HostMessage::KeyDown { key });
    let ok = run.deck.wait_for(WAIT, |sent| {
        let ok = matches!(
            sent.message,
            deckly_sdk::protocol::PluginMessage::ShowOk { .. }
        );
        ok.then_some(())
    });
    assert!(ok.is_some());
    run.minutes(60);
    assert_eq!(net.calls(), 1);
    run.deck.finish().unwrap();
}

#[test]
fn a_clock_set_back_neither_freezes_nor_hides_the_age() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    run.deck.appear("k", "current", point(7));
    run.shows("k", "7°C");
    run.settle();
    net.fail(Some(Failure::Offline));
    run.time.pass(-3 * 60);
    run.shows("k", " old");
    run.settle();
    assert_eq!(net.calls(), 2);
    net.fail(None);
    run.minutes(1);
    run.shows_only("k", "7°C", "old");
    run.deck.finish().unwrap();
}

#[test]
fn search_tells_namesakes_apart_and_the_choice_is_enough_for_a_key() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    let free = Access::Free;
    let found = run.forms.finder.find("  London ", &free).unwrap();
    let names: Vec<_> = found.iter().map(|place| place.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "London, England, United Kingdom",
            "London, Ontario, Canada",
            "Łódź, Poland"
        ]
    );
    assert_eq!(run.forms.finder.find("London", &free).unwrap(), found);
    assert_eq!(
        net.calls(),
        1,
        "an opened form asks again; the answer is kept"
    );
    assert!(
        net.lock().calls[0]
            .query
            .starts_with("name=London&count=20&")
    );
    let city = |i: usize| json!({"location":"city","city":found[i].value()});
    run.deck.appear("k", "current", city(1));
    run.shows("k", "London 43°C");
    run.deck.appear("l", "current", city(2));
    run.shows("l", "Łódź 52°C");
    run.deck.finish().unwrap();
}

#[test]
fn words_the_provider_does_not_know_do_not_hide_a_city() {
    let net = Net::default();
    let run = Run::new(net.clone(), at(NOW), None);
    let find = |text: &str| {
        let found = run.forms.finder.find(text, &Access::Free).unwrap();
        found.into_iter().map(|p| p.name).collect::<Vec<_>>()
    };
    // A country, the start of one, and one word that means nothing.
    for text in ["Kaunas Lithuania", "Kaunas lith", "Kaunas City, Lithuania"] {
        assert_eq!(find(text), ["Kaunas, Lithuania"], "{text}");
    }
    // Nothing matches the word, so it does not count.
    assert_eq!(find("Kaunas City").len(), 2);
    // The four texts, the third without its country, and "Kaunas" once.
    assert_eq!(net.calls(), 4 + 1 + 1);
    run.deck.finish().unwrap();
}

/// London was once shown to everybody who had not chosen a city.
#[test]
fn without_a_city_nothing_is_shown_or_requested() {
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    run.deck.appear("k", "current", json!({}));
    run.shows("k", "No city");
    run.deck
        .appear("own", "current", json!({"location":"city","city":""}));
    run.shows("own", "No city");
    run.minutes(60);
    assert_eq!(net.calls(), 0);
    run.deck
        .set_globals(json!({"city":"7,5,Testville, Testland"}));
    run.shows("k", "Testville");
    run.settle();
    assert_eq!(net.calls(), 1);
    run.shows("own", "No city");
    run.deck.finish().unwrap();
}

#[test]
fn forms_list_cities_and_days() {
    // The only test that uses the plugin's one global.
    let net = Net::default();
    let mut run = Run::new(net.clone(), at(NOW), None);
    *FORMS.lock().unwrap() = Some(run.forms.clone());
    // The saved city takes no request.
    assert!(run.deck.plugin_choices("city", WAIT).unwrap().is_empty());
    run.deck.set_globals(json!({"city":"lon"}));
    let saved = run.deck.plugin_choices("city", WAIT).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].label, "London, England, United Kingdom");
    let chosen = json!({"location":"city","city":"7,5,Testville, Testland"});
    run.deck.place("k", "forecast", chosen);
    let saved = run.deck.choices("k", "city", WAIT).unwrap();
    assert_eq!(saved[0].value, "7,5,Testville, Testland");
    assert_eq!(saved[0].label, "Testville, Testland");
    assert_eq!(net.calls(), 0);
    let cities = run.deck.plugin_search("city", "London", WAIT).unwrap();
    assert_eq!(cities[1].label, "London, Ontario, Canada");
    let cities = run.deck.search("k", "city", "London", WAIT).unwrap();
    assert_eq!(cities.len(), 3);
    assert_eq!(net.calls(), 1);
    net.fail(Some(Failure::Offline));
    let error = run.deck.plugin_search("city", "Paris", WAIT).unwrap_err();
    assert!(error.contains("No connection"), "{error}");
    net.fail(None);
    let days = run.deck.choices("k", "day", WAIT).unwrap();
    assert_eq!(days.len(), 7, "before the first forecast");
    let missing = json!({"access":"customer","api_key":" "});
    run.deck.set_globals(missing);
    let error = run.deck.plugin_search("city", "Paris", WAIT).unwrap_err();
    assert!(error.contains("API key"), "{error}");

    // The days a forecast has, for the place the key really shows.
    let demo = fixtures::demo().unwrap();
    run.time.set(demo.now);
    run.forms.live.update(|live| {
        for (id, forecast) in demo.places {
            let reading = Reading {
                forecast,
                fetched: demo.now,
            };
            live.readings.insert(place(id), reading);
        }
        live.trouble = None;
    });
    let count = |deck: &mut Harness, key: &str| deck.choices(key, "day", WAIT).unwrap().len();
    run.deck.set_globals(json!({"city":"lyr"}));
    run.deck.place("inherited", "forecast", json!({}));
    let own = json!({"location":"point","coordinates":"51.51, -0.13"});
    run.deck.place("own", "forecast", own);
    run.settle();
    assert_eq!(count(&mut run.deck, "inherited"), 5);
    assert_eq!(count(&mut run.deck, "own"), 7);
    run.deck.finish().unwrap();
}

#[test]
fn labels_are_names_the_lettering_has() {
    for (name, label) in [
        ("São Paulo, Brazil", "São Paulo"),
        ("Kaliningrad", "Kaliningrad"),
        ("San Francisco, California", "San Francisco"),
        ("Saint-Louis-du-Ha! Ha!", "Saint-Louis-du-Ha! Ha!"),
        ("Hawaiʻi", "Hawaiʻi"),
        ("東京, Japan", "7.0 -5.0"),
        ("<b>&\"", "<b>&\""),
        ("", "7.0 -5.0"),
    ] {
        let place = Place::new(Location::new(7., -5.).unwrap(), name);
        assert_eq!(place.label(), label, "{name}");
        assert_eq!(Place::from_value(&place.value()), Some(place));
    }
    let long = Place::new(Location::new(-7.25, 180.).unwrap(), &"й".repeat(500));
    assert!(long.value().len() <= 256);
    assert_eq!(Place::from_value("nonsense"), None);
}

/// A forecast answer with one part replaced.
fn changed(path: &str, value: serde_json::Value) -> String {
    let mut json: serde_json::Value =
        serde_json::from_str(&answer(at(NOW), "Europe/Berlin", 7.)).unwrap();
    *json.pointer_mut(path).unwrap() = value;
    json.to_string()
}

#[test]
fn answers_are_checked_before_use() {
    let good = provider::forecast(&answer(at(NOW), "Europe/Berlin", 7.)).unwrap();
    assert_eq!(good.days(at(NOW)), 7);
    assert_eq!(good.hours[0].at, at("2026-01-13T23:00Z"));

    // Rain values describe the hour before their time.
    let rain = provider::forecast(&changed("/hourly/precipitation_probability/13", json!(90)));
    let rain = rain.unwrap();
    assert_eq!(
        (rain.hours[12].rain, rain.hours[13].rain),
        (Some(90), Some(20))
    );
    let snow = provider::forecast(&changed("/hourly/weather_code/13", json!(75))).unwrap();
    assert!(snow.hours[12].condition == Some(Condition::Snow));

    // Impossible or absent values are missing readings, not failures.
    for value in [json!(null), json!(1e300), json!(-300)] {
        let forecast = provider::forecast(&changed("/hourly/temperature_2m/3", value)).unwrap();
        assert_eq!(forecast.hours[3].celsius, None);
        assert_eq!(forecast.hours[4].celsius, Some(7.));
    }
    // An unknown time zone still has its offset.
    let zone = provider::forecast(&changed("/timezone", json!("Mars/Base"))).unwrap();
    assert_eq!(zone.local(at(NOW)).hour(), 13);

    for broken in [
        String::new(),
        "<html>Sign in to the hotel</html>".into(),
        "{\"error\":true,\"reason\":\"no\"}".into(),
        "[".repeat(60_000),
        changed("/hourly/time", json!([])),
        changed("/hourly/time/3", json!(0)),
        changed("/hourly/time/191", json!(i64::MAX)),
        changed("/hourly/temperature_2m", json!([1, 2])),
        changed("/hourly/wind_speed_10m/3", json!("fast")),
        changed("/daily/sunrise", json!([])),
        changed("/daily/time/0", json!(i64::MIN)),
        changed("/utc_offset_seconds", json!(i32::MAX)),
        changed("/timezone", json!("x".repeat(70_000))),
    ] {
        assert!(provider::forecast(&broken).is_none(), "{broken:.80}");
    }
    assert!(
        provider::places("{\"generationtime_ms\":0.1}")
            .unwrap()
            .is_empty()
    );
    assert!(provider::places("{\"results\":7}").is_none());
}

#[test]
fn polar_days_and_clear_nights_look_different() {
    let start = at("2026-01-13T23:00Z").as_second();
    let mut json: serde_json::Value =
        serde_json::from_str(&answer(at(NOW), "Europe/Berlin", 7.)).unwrap();
    json["hourly"]["weather_code"] = json!(vec![0; 192]);
    // As the provider writes a day without sunset, then one without sunrise.
    json["daily"]["sunrise"][0] = json!(start);
    json["daily"]["sunset"][0] = json!(start + 86_400);
    json["daily"]["sunrise"][1] = json!(start + 86_400);
    json["daily"]["sunset"][1] = json!(start + 86_400);
    let forecast = provider::forecast(&json.to_string()).unwrap();
    assert!(matches!(forecast.sun[0].1, Daylight::PolarDay));
    assert!(matches!(forecast.sun[1].1, Daylight::PolarNight));
    let (mut deck, time) = controlled(demo("2026-01-14T02:00Z", forecast));
    deck.appear("sun", "sun", json!({}));
    assert!(image(&deck, "sun").contains("Today Sun Polar day"));
    deck.appear("now", "current", json!({}));
    assert!(image(&deck, "now").contains("London 7°C Sun"));
    time.set(at("2026-01-15T12:00Z"));
    assert!(image(&deck, "now").contains("London 7°C Clear"));
    deck.finish().unwrap();
}

/// A local web server. Every answer is made from the request's first line.
fn serve(
    reply: impl Fn(&str) -> Vec<u8> + Send + 'static,
) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let lines = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(n) if n > 0 => request.extend_from_slice(&chunk[..n]),
                    _ => break,
                }
            }
            let text = String::from_utf8_lossy(&request).into_owned();
            let line = text.lines().next().unwrap_or_default().to_owned();
            lines.lock().unwrap().push(text);
            // The client may hang up on an answer it refuses.
            let _ = stream.write_all(&reply(&line));
        }
    });
    (address, seen)
}

fn http(status: &str, headers: &str, body: &str) -> Vec<u8> {
    let length = body.len();
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n{headers}\r\n{body}"
    )
    .into_bytes()
}

const SECRET: &str = "s3cret+key/&=";
const SECRET_IN_URL: &str = "s3cret";

fn customer() -> Access {
    Access::Customer(ApiKey::new(SECRET).unwrap())
}

#[test]
fn http_answers_are_bounded_and_understood() {
    let wait = |seconds| Some(SignedDuration::from_secs(seconds));
    let bad_key = "{\"error\":true,\"reason\":\"The supplied API key is invalid.\"}";
    let huge = "x".repeat(300_000);
    let mut endless = http("200 OK", "", "");
    endless.splice(
        ..,
        b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n"
            .iter()
            .copied(),
    );
    endless.extend(huge.as_bytes());
    let free = Access::Free;
    for (name, reply, access, expected) in [
        ("fine", http("200 OK", "", "{}"), &free, Ok("{}".to_owned())),
        (
            "declared too long",
            http("200 OK", "", &huge),
            &free,
            Err(Failure::Malformed),
        ),
        ("too long", endless, &free, Err(Failure::Malformed)),
        (
            "not HTTP",
            b"hello\r\n\r\n".to_vec(),
            &free,
            Err(Failure::Malformed),
        ),
        ("hung up", Vec::new(), &free, Err(Failure::Offline)),
        (
            "wait",
            http("429 Slow", "Retry-After: 120\r\n", ""),
            &free,
            Err(Failure::Limited(wait(120))),
        ),
        (
            "wait until",
            http(
                "429 Slow",
                "Retry-After: Wed, 14 Jan 2026 12:05:00 GMT\r\n",
                "",
            ),
            &free,
            Err(Failure::Limited(wait(300))),
        ),
        (
            "odd wait",
            http("429 Slow", "Retry-After: soon\r\n", ""),
            &free,
            Err(Failure::Limited(None)),
        ),
        (
            "down",
            http("503 Down", "Retry-After: 9\r\n", ""),
            &free,
            Err(Failure::Server(wait(9))),
        ),
        (
            "blocked",
            http("403 No", "", ""),
            &free,
            Err(Failure::Limited(wait(3600))),
        ),
        (
            "bad request",
            http("400 Bad", "", "{}"),
            &free,
            Err(Failure::Rejected),
        ),
        (
            "bad key",
            http("400 Bad", "", bad_key),
            &customer(),
            Err(Failure::Key),
        ),
        (
            "no key",
            http("401 No", "", ""),
            &customer(),
            Err(Failure::Key),
        ),
        (
            "bad query",
            http("400 Bad", "", "{}"),
            &customer(),
            Err(Failure::Rejected),
        ),
    ] {
        let (address, _) = serve(move |_| reply.clone());
        let answer = Http::local(address).get(Endpoint::Forecast, access, &[], at(NOW));
        assert_eq!(answer, expected, "{name}");
    }
}

#[test]
fn redirects_are_refused_and_silence_ends() {
    let (address, seen) = serve(|line| {
        if line.contains("name=slow") {
            std::thread::sleep(Duration::from_secs(20));
        }
        http("302 Found", "Location: /elsewhere\r\n", "")
    });
    let client = Http::local(address);
    let answer = client.get(Endpoint::Forecast, &customer(), &[], at(NOW));
    assert_eq!(answer, Err(Failure::Rejected));
    assert_eq!(seen.lock().unwrap().len(), 1, "the key went no further");
    let started = Instant::now();
    let slow = [("name", "slow".to_owned())];
    let answer = client.get(Endpoint::Search, &Access::Free, &slow, at(NOW));
    assert_eq!(answer, Err(Failure::Offline));
    // Deckly gives up after five seconds.
    assert!(started.elapsed() < Duration::from_millis(4900));
}

/// Answers like Open-Meteo: customers' servers want the right key.
fn open_meteo(line: &str) -> Vec<u8> {
    let right = line.contains("apikey=right");
    let body = if line.contains("geocoding") {
        towns()
    } else {
        answer(at(NOW), "UTC", 7.)
    };
    if line.contains("customer-") && !right {
        let reason =
            format!("{{\"error\":true,\"reason\":\"The supplied API key is invalid. {line}\"}}");
        return http("400 Bad Request", "", &reason.replace('"', "'"));
    }
    http("200 OK", "", &body)
}

#[test]
fn a_failing_key_is_shown_and_never_becomes_free_access() {
    let (address, seen) = serve(open_meteo);
    let mut run = Run::new(Http::local(address), at(NOW), None);
    let account = |key: &str| json!({"access":"customer","api_key":key});
    run.deck.set_globals(account(""));
    run.deck.appear("k", "current", point(7));
    run.shows("k", "API key Enter the Open-Meteo API key");
    run.minutes(60);
    assert!(seen.lock().unwrap().is_empty(), "no key, no request");

    run.deck.set_globals(account(SECRET));
    run.shows("k", "API key Check the Open-Meteo API key");
    run.minutes(120);
    let sent = seen.lock().unwrap().clone();
    assert!((1..=5).contains(&sent.len()), "{} tries", sent.len());
    for request in &sent {
        assert!(request.starts_with("GET /customer-api.open-meteo.com/v1/forecast?"));
        assert!(request.contains("apikey=s3cret%2Bkey"), "{request}");
        assert!(request.contains("deckly-weather/"));
    }
    // The right key works at once, without a press.
    run.deck.set_globals(account("right"));
    run.shows("k", "7°C");
    run.forms
        .finder
        .find("London", &Access::Customer(ApiKey::new("right").unwrap()))
        .unwrap();
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.starts_with("GET /customer-geocoding-api.open-meteo.com/v1/search?name=London&"));

    // A key that stops working hides even readings that are still there.
    run.deck.set_globals(account("expired"));
    run.shows("k", "API key");
    let before = seen.lock().unwrap().len();
    run.deck.set_globals(json!({"access":"free"}));
    run.shows("k", "7°C");
    run.settle();
    let free = seen.lock().unwrap()[before..].to_vec();
    assert_eq!(free.len(), 1);
    assert!(free[0].starts_with("GET /api.open-meteo.com/"));
    assert!(!free[0].contains("apikey"));
    run.deck.finish().unwrap();
}

/// Set for the copy of this test program whose log the next test reads.
const LOGGED: &str = "WEATHER_TEST_LOGGED";

#[test]
fn the_key_stays_out_of_the_log_and_the_cache() {
    let folder = Folder::new("secret");
    if let Some(file) = std::env::var_os(LOGGED) {
        // Every way to fail and one to succeed, with the key.
        let (address, _) = serve(|line| {
            if line.contains("latitude=1&") {
                http("200 OK", "", line)
            } else if line.contains("latitude=2&") {
                http("500 Broken", "", line)
            } else if line.contains("latitude=3&") || line.contains("geocoding") {
                open_meteo(line)
            } else {
                http("200 OK", "", &answer(at(NOW), "UTC", 7.))
            }
        });
        let mut run = Run::new(Http::local(address), at(NOW), Some(Path::new(&file)));
        let account = json!({"access":"customer","api_key":SECRET,"refresh":"often"});
        run.deck.set_globals(account);
        for (latitude, shown) in [(7, "7°C"), (1, "No data"), (2, "No data"), (3, "API key")] {
            run.deck
                .appear(&latitude.to_string(), "current", point(latitude));
            // Longer than the wait the place before it may have left.
            run.minutes(20);
            run.shows(&latitude.to_string(), shown);
            run.settle();
        }
        let _ = run.forms.finder.find("London", &customer());
        let nobody = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let _ = Http::local(nobody).get(Endpoint::Search, &customer(), &[], at(NOW));
        run.deck.finish().unwrap();
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "--nocapture",
            "tests::live::the_key_stays_out_of_the_log_and_the_cache",
        ])
        .env(LOGGED, folder.file())
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr) + String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("Open-Meteo refused the API key"), "{log}");
    assert!(log.contains("city search failed"), "{log}");
    assert!(!log.contains(SECRET_IN_URL), "{log}");
    let saved = std::fs::read_to_string(folder.file()).unwrap();
    assert!(saved.contains("temperature_2m"));
    assert!(!saved.contains(SECRET_IN_URL));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(folder.file())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "other users can read the places");
    }
}

/// Asks the real Open-Meteo: `cargo test real_search -- --ignored --nocapture`.
#[test]
#[ignore = "needs the internet"]
fn real_search_finds_what_people_type() {
    let run = Run::new(Http::new(), Timestamp::now(), None);
    for (text, first) in [
        ("Vilnius City", "Vilnius"),
        ("Kaunas Lithuania", "Kaunas"),
        ("klaipeda", "Klaip"),
        ("London United Kingdom", "London, England"),
        ("Springfield Illinois", "Springfield, Illinois"),
        ("New York City", "New York"),
        ("Rio de Janeiro", "Rio de Janeiro"),
    ] {
        let started = Instant::now();
        let found = run.forms.finder.find(text, &Access::Free).unwrap();
        eprintln!("{text}: {:?} in {:?}", found[0].name, started.elapsed());
        assert!(found[0].name.starts_with(first), "{text}: {found:?}");
    }
    run.deck.finish().unwrap();
}
