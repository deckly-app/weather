//! One bounded HTTPS request to Open-Meteo, and what its answer means.

use jiff::{SignedDuration, Timestamp};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// A subscriber's own key. It has no `Debug` or `Display` that shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }
}

/// How the user chose to reach Open-Meteo. A key that is missing or refused
/// never turns into free access.
#[derive(Clone, PartialEq, Eq)]
pub enum Access {
    Free,
    Customer(ApiKey),
    MissingKey,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Endpoint {
    Forecast,
    Search,
}

impl Endpoint {
    /// Real answers are about 7 KB and up to a few tens of KB.
    fn limit(self) -> u64 {
        match self {
            Self::Forecast => crate::provider::MAX_FORECAST as u64,
            Self::Search => 256 * 1024,
        }
    }

    /// For the whole request, from the name lookup to the last byte. Deckly
    /// waits five seconds for a list of choices.
    fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::Forecast => 10,
            Self::Search => 4,
        })
    }
}

/// Why there is no answer. It never carries the address or the provider's
/// own words, which could repeat the key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failure {
    Offline,
    /// Too many requests, and how long the provider asks to wait.
    Limited(Option<SignedDuration>),
    Key,
    Server(Option<SignedDuration>),
    /// The provider does not accept this request.
    Rejected,
    /// Too large, or not what the provider documents.
    Malformed,
}

pub trait Transport: Send + Sync {
    fn get(
        &self,
        endpoint: Endpoint,
        access: &Access,
        query: &[(&str, String)],
        now: Timestamp,
    ) -> Result<String, Failure>;
}

pub struct Http {
    agent: ureq::Agent,
    /// Stands in for `https://<host>` in tests.
    #[cfg(test)]
    local: Option<String>,
}

impl Http {
    pub fn new() -> Self {
        Self {
            agent: agent(true),
            #[cfg(test)]
            local: None,
        }
    }

    /// Sends everything to `http://address/<host>/<path>`.
    #[cfg(test)]
    pub fn local(address: std::net::SocketAddr) -> Self {
        Self {
            agent: agent(false),
            local: Some(format!("http://{address}/")),
        }
    }

    fn base(&self) -> &str {
        #[cfg(test)]
        if let Some(local) = &self.local {
            return local;
        }
        "https://"
    }
}

fn agent(real: bool) -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .build();
    let mut config = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(real)
        .http_status_as_error(false)
        // The API does not redirect. Following one could hand the key to
        // another host.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .max_response_header_size(16 * 1024)
        .user_agent(concat!("deckly-weather/", env!("CARGO_PKG_VERSION")));
    if !real {
        config = config.proxy(None);
    }
    config.build().new_agent()
}

impl Transport for Http {
    fn get(
        &self,
        endpoint: Endpoint,
        access: &Access,
        query: &[(&str, String)],
        now: Timestamp,
    ) -> Result<String, Failure> {
        let (host, path) = match endpoint {
            Endpoint::Forecast => ("api.open-meteo.com", "v1/forecast"),
            Endpoint::Search => ("geocoding-api.open-meteo.com", "v1/search"),
        };
        let (prefix, key) = match access {
            Access::Free => ("", None),
            Access::Customer(key) => ("customer-", Some(key)),
            Access::MissingKey => return Err(Failure::Key),
        };
        let mut request = self
            .agent
            .get(format!("{}{prefix}{host}/{path}", self.base()))
            .query_pairs(query.iter().map(|(name, value)| (*name, value.as_str())));
        if let Some(ApiKey(key)) = key {
            request = request.query("apikey", key);
        }
        let mut response = request
            .config()
            .timeout_global(Some(endpoint.timeout()))
            .build()
            .call()
            .map_err(failure)?;
        let status = response.status().as_u16();
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|value| retry_after(value.to_str().ok()?, now));
        let mut body = |limit| {
            let body = response.body_mut().with_config().limit(limit);
            body.read_to_vec().map_err(failure)
        };
        match status {
            200 => String::from_utf8(body(endpoint.limit())?).map_err(|_| Failure::Malformed),
            429 => Err(Failure::Limited(wait)),
            401..=403 if key.is_some() => Err(Failure::Key),
            // Free access is refused by address, "without notice".
            403 => Err(Failure::Limited(
                wait.or(Some(SignedDuration::from_hours(1))),
            )),
            // An unknown key is a 400 whose reason names the API key.
            400 if key.is_some() => {
                let reason = body(4096).unwrap_or_default();
                let reason = String::from_utf8_lossy(&reason).to_ascii_lowercase();
                let about_key = reason.contains("api key") || reason.contains("apikey");
                Err(if about_key {
                    Failure::Key
                } else {
                    Failure::Rejected
                })
            }
            408 | 500.. => Err(Failure::Server(wait)),
            _ => Err(Failure::Rejected),
        }
    }
}

fn failure(error: ureq::Error) -> Failure {
    match error {
        ureq::Error::BodyExceedsLimit(_)
        | ureq::Error::LargeResponseHeader(..)
        | ureq::Error::Protocol(_)
        | ureq::Error::Http(_) => Failure::Malformed,
        _ => Failure::Offline,
    }
}

/// Seconds, or an HTTP date.
fn retry_after(text: &str, now: Timestamp) -> Option<SignedDuration> {
    let text = text.trim();
    let wait = match text.parse::<u32>() {
        Ok(seconds) => SignedDuration::from_secs(seconds.into()),
        Err(_) => {
            let at = jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(text);
            at.ok()?.duration_since(now)
        }
    };
    (wait > SignedDuration::ZERO).then_some(wait)
}
