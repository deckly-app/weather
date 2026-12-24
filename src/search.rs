//! City search for the settings forms. Deckly asks on a thread of its own,
//! so waiting for the provider here holds up no key.

use crate::http::{Access, Endpoint, Failure, Transport};
use crate::live::Clock;
use crate::provider;
use crate::service::Limiter;
use crate::weather::Place;
use jiff::SignedDuration;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// Forms ask again whenever they open; these need no new request.
const REMEMBERED: usize = 16;

type Found = (Access, String, Vec<Place>);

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

    /// The places a name matches, or what to tell the user.
    pub fn find(&self, name: &str, access: &Access) -> Result<Vec<Place>, String> {
        if *access == Access::MissingKey {
            return Err("Enter the Open-Meteo API key in the plugin's settings.".into());
        }
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let known = {
            let recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
            let known = recent.iter().find(|(a, n, _)| a == access && *n == name);
            known.map(|(.., places)| places.clone())
        };
        if let Some(places) = known {
            return Ok(places);
        }
        let now = (self.clock)();
        let limiter = || self.limiter.lock().unwrap_or_else(PoisonError::into_inner);
        if !limiter().take(now) {
            return Err("Too many requests to Open-Meteo. Try again later.".into());
        }
        let query = provider::search_query(&name);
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
        recent.push_front((access.clone(), name, places.clone()));
        Ok(places)
    }
}
