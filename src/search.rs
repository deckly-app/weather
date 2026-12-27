//! City search for the settings forms. Deckly asks on a thread of its own,
//! so waiting for the provider here holds up no key.

use crate::http::{Access, Endpoint, Failure, Transport};
use crate::live::Clock;
use crate::provider::{self, MAX_RESULTS, RESULTS};
use crate::service::Limiter;
use crate::weather::Place;
use jiff::SignedDuration;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Typing back and forth asks the same again; these need no new request.
const REMEMBERED: usize = 32;

type Found = (Access, String, usize, Vec<Place>);

/// Shorter names tried after the one that was typed.
const MORE_TRIES: usize = 3;
/// No new try after this.
const LAST_TRY: Duration = Duration::from_millis(900);

/// The places that have most of these words in their region or country.
fn matching(places: Vec<Place>, words: &[&str]) -> Vec<Place> {
    let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let score = |place: &Place| {
        let name = place.name.to_lowercase();
        let has = |word: &&String| {
            name.split([' ', ',', '-'])
                .any(|part| part.starts_with(word.as_str()))
        };
        words.iter().filter(has).count()
    };
    let best = places.iter().map(score).max().unwrap_or(0);
    places.into_iter().filter(|p| score(p) == best).collect()
}

pub struct Finder {
    transport: Arc<dyn Transport>,
    clock: Clock,
    limiter: Arc<Mutex<Limiter>>,
    recent: Mutex<VecDeque<Found>>,
}

impl Finder {
    pub fn new(transport: Arc<dyn Transport>, clock: Clock, limiter: Arc<Mutex<Limiter>>) -> Self {
        Self {
            transport,
            clock,
            limiter,
            recent: Mutex::default(),
        }
    }

    /// The places a name matches, or what to tell the user. When the exact
    /// words find nothing, the last ones are taken as a region, a country or
    /// a word like "city": `Kaunas Lithuania`, `Vilnius City`.
    pub fn find(&self, name: &str, access: &Access) -> Result<Vec<Place>, String> {
        if *access == Access::MissingKey {
            return Err("Enter the Open-Meteo API key in the plugin's settings.".into());
        }
        let started = Instant::now();
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut found = self.ask(&name, RESULTS, access)?;
        let words: Vec<&str> = name
            .split([' ', ','])
            .filter(|word| !word.is_empty())
            .collect();
        for kept in (1..words.len()).rev().take(MORE_TRIES) {
            // Deckly waits five seconds and one answer may take four.
            if !found.is_empty() || started.elapsed() > LAST_TRY {
                break;
            }
            let (town, rest) = words.split_at(kept);
            found = matching(self.ask(&town.join(" "), MAX_RESULTS, access)?, rest);
        }
        found.truncate(RESULTS);
        Ok(found)
    }

    /// One search, remembered.
    fn ask(&self, name: &str, count: usize, access: &Access) -> Result<Vec<Place>, String> {
        let known = {
            let recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
            let same = |(a, n, c, _): &&Found| a == access && n == name && *c == count;
            recent.iter().find(same).map(|(.., places)| places.clone())
        };
        if let Some(places) = known {
            return Ok(places);
        }
        let now = (self.clock)();
        let limiter = || self.limiter.lock().unwrap_or_else(PoisonError::into_inner);
        if !limiter().take_search(now) {
            return Err("Too many searches. Wait a minute.".into());
        }
        let query = provider::search_query(name, count);
        let answer = self.transport.get(Endpoint::Search, access, &query, now);
        let places = answer
            .and_then(|answer| provider::places(&answer).ok_or(Failure::Malformed))
            .map_err(|failure| {
                eprintln!("Weather: city search failed: {failure:?}");
                match failure {
                    Failure::Offline => "No connection to Open-Meteo. Try again.",
                    Failure::Limited(wait) => {
                        let wait = wait.unwrap_or(SignedDuration::from_mins(2));
                        limiter().stop(now, wait);
                        "Open-Meteo's request limit is reached. Try again later."
                    }
                    Failure::Key => "Open-Meteo refused the API key. Check the plugin's settings.",
                    _ => "Open-Meteo gave no usable answer. Try again later.",
                }
            })?;
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.truncate(REMEMBERED - 1);
        recent.push_front((access.clone(), name.to_owned(), count, places.clone()));
        Ok(places)
    }
}
