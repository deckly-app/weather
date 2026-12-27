//! What the keys draw from: the latest forecast of each place, how old it
//! is, and what is wrong when there is none. Only the service changes it.

use crate::service::Event;
use crate::weather::{DAYS, Forecast, Location};
use jiff::{SignedDuration, Timestamp};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    Offline,
    Limited,
    Key,
    MissingKey,
    Service,
}

pub struct Reading {
    pub forecast: Forecast,
    /// When the provider answered.
    pub fetched: Timestamp,
    /// Saved by an earlier run; nothing has confirmed it since.
    pub saved: bool,
}

pub struct Live {
    pub clock: Clock,
    pub readings: HashMap<Location, Reading>,
    /// What keeps every place from being refreshed.
    pub trouble: Option<Trouble>,
    /// Places the provider gave no usable answer for.
    pub refused: HashMap<Location, Trouble>,
    pub interval: SignedDuration,
    /// How long a view opened by a press stays.
    pub preview: Duration,
    pub service: Option<Sender<Event>>,
}

/// How far past the refresh interval a reading may be before its age shows:
/// time for a few retries, but not for a missed refresh to pass unseen.
const GRACE: SignedDuration = SignedDuration::from_mins(15);
/// How far ahead of this computer's clock a reading may seem to be.
pub const SKEW: SignedDuration = SignedDuration::from_mins(5);

impl Live {
    pub fn now(&self) -> Timestamp {
        (self.clock)()
    }

    /// The reading for a place, or why there is none. A key the provider
    /// refuses hides readings too: only the user can fix it.
    pub fn shown(&self, location: Location) -> Result<&Reading, Option<Trouble>> {
        if let Some(trouble @ (Trouble::Key | Trouble::MissingKey)) = self.trouble {
            return Err(Some(trouble));
        }
        let trouble = self.refused.get(&location).copied().or(self.trouble);
        self.readings.get(&location).ok_or(trouble)
    }

    /// How old a reading is, once that matters.
    pub fn age(&self, reading: &Reading) -> Option<String> {
        let age = self.now().duration_since(reading.fetched);
        if age < -SKEW {
            // The clock moved back; the true age is unknown.
            return Some("old".into());
        }
        if !reading.saved && age < self.interval + GRACE {
            return None;
        }
        let minutes = age.as_mins().max(1);
        Some(match minutes {
            0..60 => format!("{minutes} min old"),
            60..1440 => format!("{} h old", minutes / 60),
            _ => format!("{} d old", minutes / 1440),
        })
    }

    /// The local days that can be shown for a place now.
    pub fn days(&self, location: Location) -> usize {
        let reading = self.shown(location).ok();
        reading.map_or(0, |r| r.forecast.days(self.now()).min(DAYS))
    }

    pub fn send(&self, event: Event) {
        if let Some(service) = &self.service {
            let _ = service.send(event);
        }
    }
}

impl Default for Live {
    fn default() -> Self {
        Self {
            clock: Arc::new(Timestamp::now),
            readings: HashMap::new(),
            trouble: None,
            refused: HashMap::new(),
            interval: SignedDuration::from_mins(15),
            preview: Duration::from_secs(10),
            service: None,
        }
    }
}
