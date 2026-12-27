//! Keeps the forecasts of the places on visible keys fresh. One thread
//! decides what to request and when, short-lived threads wait for the
//! answers, and the keys only ever read the result.

use crate::cache::{self, Kept, MAX_PLACES};
use crate::http::{Access, Endpoint, Failure, Transport};
use crate::live::{Clock, Live, Reading, SKEW, Trouble};
use crate::provider;
use crate::weather::{Forecast, Location};
use deckly_sdk::prelude::*;
use jiff::{SignedDuration, Timestamp};
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Two answers at a time, so that one slow place does not hold up the rest.
const MAX_IN_FLIGHT: usize = 2;
/// Requests in a minute after which forecasts wait. The provider allows 600.
const MAX_PER_MINUTE: usize = 20;
/// And after which searches do: someone typing should not have to.
const MAX_WITH_SEARCHES: usize = 60;
/// The least time between two requests for one place, whoever asks.
const MANUAL: SignedDuration = SignedDuration::from_mins(1);
/// The longest wait a provider can impose: its limits reset daily.
const MAX_WAIT: SignedDuration = SignedDuration::from_hours(24);

/// Tells whether a refresh asked for by a press worked.
pub type Reply = Box<dyn FnOnce(bool) + Send>;

pub enum Event {
    /// A key now shows this place, or none.
    Want {
        key: String,
        location: Option<Location>,
    },
    Refresh {
        location: Location,
        reply: Reply,
    },
    Account {
        access: Access,
        interval: SignedDuration,
    },
    Answer {
        location: Location,
        epoch: u64,
        result: Result<Box<(Forecast, String)>, Failure>,
    },
    /// Looks at the clock again.
    #[cfg(test)]
    Wake,
    /// Answers once nothing is on its way.
    #[cfg(test)]
    Settled(Sender<()>),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A wait that also ends when the computer's clock is set back.
#[derive(Clone, Copy)]
struct Pause {
    since: Timestamp,
    until: Timestamp,
}

impl Pause {
    fn new(now: Timestamp, wait: SignedDuration) -> Self {
        let until = now.checked_add(wait.min(MAX_WAIT)).unwrap_or(now);
        Self { since: now, until }
    }

    fn active(&self, now: Timestamp) -> bool {
        self.since <= now && now < self.until
    }
}

/// The bound on all requests, shared by forecasts and city searches.
#[derive(Default)]
pub struct Limiter {
    recent: Vec<Timestamp>,
    /// The provider asked for a pause.
    pause: Option<Pause>,
}

impl Limiter {
    /// When the next request may go; `None` is now.
    fn ready(&mut self, now: Timestamp) -> Option<Timestamp> {
        self.ready_below(MAX_PER_MINUTE, now)
    }

    fn ready_below(&mut self, most: usize, now: Timestamp) -> Option<Timestamp> {
        if let Some(pause) = self.pause.filter(|p| p.active(now)) {
            return Some(pause.until);
        }
        let minute = SignedDuration::from_mins(1);
        self.recent
            .retain(|at| *at <= now && now.duration_since(*at) < minute);
        let over = self.recent.len().checked_sub(most)?;
        self.recent.get(over).map(|at| *at + minute)
    }

    pub fn take(&mut self, now: Timestamp) -> bool {
        self.take_below(MAX_PER_MINUTE, now)
    }

    pub fn take_search(&mut self, now: Timestamp) -> bool {
        self.take_below(MAX_WITH_SEARCHES, now)
    }

    fn take_below(&mut self, most: usize, now: Timestamp) -> bool {
        let free = self.ready_below(most, now).is_none();
        if free {
            self.recent.push(now);
        }
        free
    }

    pub fn stop(&mut self, now: Timestamp, wait: SignedDuration) {
        self.pause = Some(Pause::new(now, wait));
    }
}

/// Failures in a row, and the wait they lead to.
#[derive(Default)]
struct Backoff {
    failures: u32,
    pause: Option<Pause>,
}

impl Backoff {
    fn active(&self, now: Timestamp) -> bool {
        self.pause.is_some_and(|p| p.active(now))
    }

    /// Doubles the wait with every failure, up to `longest`. A random part
    /// keeps many computers from coming back at the same moment.
    fn fail(
        &mut self,
        now: Timestamp,
        (first, longest): (SignedDuration, SignedDuration),
        asked: Option<SignedDuration>,
        random: f64,
    ) -> SignedDuration {
        let doubled = first.saturating_mul(1 << self.failures.min(12));
        self.failures = self.failures.saturating_add(1);
        let own = doubled.min(longest).mul_f64(0.5 + 0.5 * random);
        // Never sooner than asked.
        let asked = asked.map(|wait| {
            let wait = wait.min(MAX_WAIT);
            wait + SignedDuration::from_secs_f64(30. * random)
        });
        let wait = asked.map_or(own, |asked| asked.max(own));
        self.pause = Some(Pause::new(now, wait));
        wait
    }
}

const fn minutes(first: i64, longest: i64) -> (SignedDuration, SignedDuration) {
    (
        SignedDuration::from_mins(first),
        SignedDuration::from_mins(longest),
    )
}

/// What the service remembers of one place.
#[derive(Default)]
struct Track {
    attempted: Option<Timestamp>,
    in_flight: bool,
    /// Refresh even if the reading is fresh.
    forced: bool,
    replies: Vec<Reply>,
    backoff: Backoff,
    /// 0 to 1, new for every reading.
    random: f64,
}

/// What a plugin run depends on; tests bring their own.
#[derive(Clone)]
pub struct Setup {
    pub transport: Arc<dyn Transport>,
    pub clock: Clock,
    pub cache: Option<PathBuf>,
    /// 0 to 1.
    pub random: fn() -> f64,
    pub preview: Duration,
}

/// Good enough to spread requests; nothing secret depends on it.
pub fn random() -> f64 {
    RandomState::new().hash_one(0) as f64 / u64::MAX as f64
}

pub struct Service {
    setup: Setup,
    live: Shared<Live>,
    events: Sender<Event>,
    limiter: Arc<Mutex<Limiter>>,
    /// Unknown until Deckly sends the plugin's settings.
    access: Option<Access>,
    /// Counts changes of access: a failure from before one says nothing.
    epoch: u64,
    interval: SignedDuration,
    /// By key context.
    wanted: HashMap<String, Location>,
    tracks: HashMap<Location, Track>,
    /// Failures that concern every place.
    backoff: Backoff,
    kept: HashMap<Location, Kept>,
    unsaved: bool,
    #[cfg(test)]
    settled: Vec<Sender<()>>,
}

impl Service {
    pub fn new(
        setup: Setup,
        live: Shared<Live>,
        events: Sender<Event>,
        limiter: Arc<Mutex<Limiter>>,
    ) -> Self {
        Self {
            setup,
            live,
            events,
            limiter,
            access: None,
            epoch: 0,
            interval: SignedDuration::from_mins(15),
            wanted: HashMap::new(),
            tracks: HashMap::new(),
            backoff: Backoff::default(),
            kept: HashMap::new(),
            unsaved: false,
            #[cfg(test)]
            settled: Vec::new(),
        }
    }

    pub fn run(mut self, events: Receiver<Event>) {
        self.load();
        loop {
            let now = (self.setup.clock)();
            self.request_due(now);
            if self.in_flight() == 0 {
                self.save();
                #[cfg(test)]
                for settled in self.settled.drain(..) {
                    let _ = settled.send(());
                }
            }
            let event = match self.sleep(now) {
                // Nothing to show or refresh: no timer at all.
                None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(wait) => events.recv_timeout(wait),
            };
            match event {
                Ok(event) => self.handle(event),
                // An hour, a day or an age may have changed. The SDK sends
                // only the keys that look different.
                Err(RecvTimeoutError::Timeout) => self.live.update(|_| {}),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn load(&mut self) {
        let Some(path) = &self.setup.cache else {
            return;
        };
        let loaded = match cache::load(path, (self.setup.clock)()) {
            Ok(loaded) => loaded,
            Err(e) => {
                eprintln!("Weather: starting without saved forecasts: {}", e.kind());
                return;
            }
        };
        self.live.update(|live| {
            for (kept, forecast) in loaded {
                let reading = Reading {
                    forecast,
                    fetched: kept.fetched,
                    saved: true,
                };
                live.readings.entry(kept.location).or_insert(reading);
                self.kept.insert(kept.location, kept);
            }
        });
    }

    fn save(&mut self) {
        if !std::mem::take(&mut self.unsaved) {
            return;
        }
        if let Some(path) = &self.setup.cache
            && let Err(e) = cache::save(path, self.kept.values())
        {
            eprintln!("Weather: cannot save forecasts: {}", e.kind());
        }
    }

    fn in_flight(&self) -> usize {
        self.tracks.values().filter(|t| t.in_flight).count()
    }

    fn wants(&self, location: Location) -> bool {
        self.wanted.values().any(|wanted| *wanted == location)
    }

    /// When a place on a key needs its next request. `None` is now.
    fn due(&self, location: Location, track: &Track, now: Timestamp) -> Option<Timestamp> {
        if track.forced {
            return None;
        }
        if let Some(pause) = track.backoff.pause.filter(|p| p.active(now)) {
            return Some(pause.until);
        }
        // Up to a twentieth later, so that keys and computers started
        // together drift apart.
        let interval = self.interval + self.interval.mul_f64(0.05 * track.random);
        let fetched = self
            .live
            .read(|live| live.readings.get(&location).map(|r| r.fetched))?;
        let due = fetched.checked_add(interval).ok()?;
        (fetched <= now + SKEW && now < due).then_some(due)
    }

    fn request_due(&mut self, now: Timestamp) {
        let access = match &self.access {
            Some(access) if *access != Access::MissingKey => access.clone(),
            _ => return,
        };
        // After a failure one request finds out whether the rest may follow.
        let most = if self.backoff.failures > 0 {
            1
        } else {
            MAX_IN_FLIGHT
        };
        while self.in_flight() < most && !self.backoff.active(now) {
            let next = self
                .tracks
                .iter()
                .filter(|(location, track)| {
                    !track.in_flight
                        && (track.forced || self.wants(**location))
                        && self.due(**location, track, now).is_none()
                })
                // The one that waited longest, so that none is left out.
                .min_by_key(|(_, track)| track.attempted)
                .map(|(location, _)| *location);
            let Some(location) = next else { return };
            if !lock(&self.limiter).take(now) {
                return;
            }
            if let Some(track) = self.tracks.get_mut(&location) {
                track.attempted = Some(now);
                track.in_flight = true;
                track.forced = false;
            }
            self.request(location, access.clone());
        }
    }

    fn request(&self, location: Location, access: Access) {
        let transport = self.setup.transport.clone();
        let clock = self.setup.clock.clone();
        let events = self.events.clone();
        let epoch = self.epoch;
        let fetch = move || {
            let query = provider::forecast_query(location);
            let answer = transport.get(Endpoint::Forecast, &access, &query, clock())?;
            let forecast = provider::forecast(&answer).ok_or(Failure::Malformed)?;
            Ok(Box::new((forecast, answer)))
        };
        let answer = move || {
            // An answer must always come, or the place would wait forever.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch))
                .unwrap_or(Err(Failure::Malformed));
            let _ = events.send(Event::Answer {
                location,
                epoch,
                result,
            });
        };
        let thread = std::thread::Builder::new().name("weather-request".into());
        if let Err(e) = thread.spawn(answer) {
            eprintln!("Weather: cannot start a request: {e}");
            let _ = self.events.send(Event::Answer {
                location,
                epoch,
                result: Err(Failure::Offline),
            });
        }
    }

    /// How long nothing can happen by itself; `None` is until the next event.
    fn sleep(&self, now: Timestamp) -> Option<Duration> {
        if self.wanted.is_empty() && !self.tracks.values().any(|t| t.forced) {
            return None;
        }
        let minute = Timestamp::from_second((now.as_second().div_euclid(60) + 1) * 60).ok();
        let paused = self.backoff.pause.map(|p| p.until);
        let limited = lock(&self.limiter).ready(now);
        let due = self.wanted.values().filter_map(|location| {
            let track = self.tracks.get(location)?;
            self.due(*location, track, now)
        });
        let next = due
            .chain(minute)
            .chain(paused)
            .chain(limited)
            .filter(|at| *at > now)
            .min();
        let wait = next.map_or(60_000, |at| at.duration_since(now).as_millis());
        // Never a busy loop, whatever the clock does.
        Some(Duration::from_millis(wait.clamp(50, 60_000) as u64))
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Want { key, location } => {
                match location {
                    Some(location) => {
                        self.tracks.entry(location).or_default();
                        self.wanted.insert(key, location);
                    }
                    None => {
                        self.wanted.remove(&key);
                    }
                }
                self.forget_unused();
            }
            Event::Refresh { location, reply } => self.refresh(location, reply),
            Event::Account { access, interval } => self.account(access, interval),
            Event::Answer {
                location,
                epoch,
                result,
            } => self.answer(location, epoch, result),
            #[cfg(test)]
            Event::Wake => self.live.update(|_| {}),
            #[cfg(test)]
            Event::Settled(settled) => self.settled.push(settled),
        }
    }

    /// A press asks for new readings. It may cut a retry wait short, but not
    /// one the provider asked for, and not more than once a minute.
    fn refresh(&mut self, location: Location, reply: Reply) {
        let now = (self.setup.clock)();
        let limited = lock(&self.limiter).ready(now).is_some();
        let usable = matches!(self.access, Some(Access::Free | Access::Customer(_)));
        let track = self.tracks.entry(location).or_default();
        if track.in_flight || track.forced {
            // The answer on its way serves every press.
            if track.replies.len() < MAX_PLACES {
                track.replies.push(reply);
            }
            return;
        }
        let recent = track.attempted.is_some_and(|at| {
            let since = now.duration_since(at);
            (SignedDuration::ZERO..MANUAL).contains(&since)
        });
        if !usable || limited || recent {
            let worked = usable && track.backoff.failures == 0 && self.backoff.failures == 0;
            reply(worked && recent);
            return;
        }
        track.forced = true;
        track.replies.push(reply);
        track.backoff.pause = None;
        self.backoff.pause = None;
    }

    fn account(&mut self, access: Access, interval: SignedDuration) {
        self.interval = interval;
        let changed = self.access.as_ref() != Some(&access);
        let missing = access == Access::MissingKey;
        if changed {
            self.epoch += 1;
            if matches!(access, Access::Customer(_)) {
                // A pause of the free service does not concern subscribers.
                lock(&self.limiter).pause = None;
            }
            self.access = Some(access);
            self.backoff = Backoff::default();
            for track in self.tracks.values_mut() {
                track.backoff = Backoff::default();
                if missing {
                    track.forced = false;
                    track.replies.drain(..).for_each(|reply| reply(false));
                }
            }
            // One request tells at once whether a new key works.
            if self.epoch > 1 && !missing {
                let shown = self.wanted.values().next();
                if let Some(track) = shown.and_then(|at| self.tracks.get_mut(at)) {
                    track.forced = !track.in_flight;
                }
            }
        }
        self.live.update(|live| {
            live.interval = interval;
            if changed {
                live.refused.clear();
                live.trouble = missing.then_some(Trouble::MissingKey);
            }
        });
    }

    fn answer(
        &mut self,
        location: Location,
        epoch: u64,
        result: Result<Box<(Forecast, String)>, Failure>,
    ) {
        let now = (self.setup.clock)();
        let current = epoch == self.epoch;
        let track = self.tracks.entry(location).or_default();
        track.in_flight = false;
        if !current {
            // Asked with another key, or without one: ask again.
            track.forced = !track.replies.is_empty();
            return;
        }
        let worked = result.is_ok();
        let replies = std::mem::take(&mut track.replies);
        match result {
            Ok(answer) => {
                let (forecast, answer) = *answer;
                track.backoff = Backoff::default();
                track.random = (self.setup.random)();
                if self.backoff.failures > 0 {
                    eprintln!("Weather: Open-Meteo answers again");
                }
                self.backoff = Backoff::default();
                let kept = Kept {
                    location,
                    fetched: now,
                    answer,
                };
                self.kept.insert(location, kept);
                self.unsaved = true;
                let reading = Reading {
                    forecast,
                    fetched: now,
                    saved: false,
                };
                self.live.update(|live| {
                    live.trouble = None;
                    live.refused.remove(&location);
                    live.readings.insert(location, reading);
                });
                self.forget_unused();
            }
            Err(failure) => self.failed(location, failure, now),
        }
        for reply in replies {
            reply(worked);
        }
    }

    fn failed(&mut self, location: Location, failure: Failure, now: Timestamp) {
        let (trouble, waits, asked, what) = match failure {
            Failure::Offline => {
                let waits = (SignedDuration::from_secs(30), SignedDuration::from_mins(5));
                (Trouble::Offline, waits, None, "no connection to Open-Meteo")
            }
            Failure::Limited(asked) => (
                Trouble::Limited,
                minutes(2, 60),
                asked,
                "Open-Meteo's request limit is reached",
            ),
            Failure::Key => (
                Trouble::Key,
                minutes(60, 60),
                None,
                "Open-Meteo refused the API key",
            ),
            Failure::Server(asked) => (
                Trouble::Service,
                minutes(1, 60),
                asked,
                "Open-Meteo has a problem",
            ),
            Failure::Rejected | Failure::Malformed => (
                Trouble::Service,
                minutes(1, 60),
                None,
                "Open-Meteo gave no usable answer for one place",
            ),
        };
        let random = (self.setup.random)();
        let one_place = matches!(failure, Failure::Rejected | Failure::Malformed);
        let backoff = match self.tracks.get_mut(&location) {
            Some(track) if one_place => &mut track.backoff,
            _ => &mut self.backoff,
        };
        let wait = backoff.fail(now, waits, asked, random);
        eprintln!("Weather: {what}; next try in {} s", wait.as_secs());
        if trouble == Trouble::Limited {
            lock(&self.limiter).stop(now, wait);
        }
        self.live.update(|live| {
            if one_place {
                live.refused.insert(location, trouble);
            } else {
                live.trouble = Some(trouble);
            }
        });
    }

    /// Keeps the places in use and the most recent others.
    fn forget_unused(&mut self) {
        let wanted: Vec<Location> = self.wanted.values().copied().collect();
        let now = (self.setup.clock)();
        self.tracks.retain(|location, track| {
            wanted.contains(location)
                || track.in_flight
                || track.forced
                // So that switching back and forth cannot dodge the limits.
                || track.backoff.active(now)
                || track
                    .attempted
                    .is_some_and(|at| now.duration_since(at).abs() < MANUAL)
        });
        let mut evicted = Vec::new();
        while self.kept.len() > MAX_PLACES {
            let oldest = self
                .kept
                .values()
                .min_by_key(|kept| (wanted.contains(&kept.location), kept.fetched))
                .map(|kept| kept.location);
            let Some(oldest) = oldest else { break };
            self.kept.remove(&oldest);
            // A place on a key keeps its reading, only not on disk.
            if !wanted.contains(&oldest) {
                evicted.push(oldest);
            }
        }
        let refused = |live: &Live| live.refused.keys().any(|at| !wanted.contains(at));
        if !evicted.is_empty() || self.live.read(refused) {
            self.live.update(|live| {
                live.readings.retain(|at, _| !evicted.contains(at));
                live.refused.retain(|at, _| wanted.contains(at));
            });
        }
    }
}

#[cfg(test)]
#[test]
fn waits_grow_with_a_random_part_and_never_undercut_the_provider() {
    let now = Timestamp::UNIX_EPOCH;
    let mut backoff = Backoff::default();
    let bounds = minutes(1, 60);
    let mut last = SignedDuration::ZERO;
    for _ in 0..100 {
        let wait = backoff.fail(now, bounds, None, 0.);
        assert!(wait >= last && wait <= bounds.1);
        last = wait;
    }
    assert_eq!(last, SignedDuration::from_mins(30));
    assert_eq!(backoff.fail(now, bounds, None, 1.), bounds.1);
    for random in [0., 0.5, 1.] {
        let asked = SignedDuration::from_hours(2);
        assert!(backoff.fail(now, bounds, Some(asked), random) >= asked);
    }
    let forever = SignedDuration::MAX;
    assert!(backoff.fail(now, bounds, Some(forever), 0.) <= MAX_WAIT);
    assert!(backoff.active(now) && !backoff.active(now - SignedDuration::from_secs(1)));
}
