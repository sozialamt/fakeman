//! Randomness and clock used while generating values.

use chrono::{DateTime, Utc};
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::locale::Locale;

/// The source of randomness for one generation pass, plus the reference time that
/// relative date generators (`date.past`, `date.future`) count from, and the
/// locale that text generators use.
///
/// A context created with [`GenContext::seeded`] and a fixed time via [`GenContext::at`]
/// produces exactly the same values every time.
pub struct GenContext {
    pub rng: StdRng,
    pub now: DateTime<Utc>,
    pub locale: Locale,
}

impl GenContext {
    /// Seeds from the operating system and uses the current time.
    pub fn new() -> Self {
        Self {
            rng: rand::make_rng(),
            now: Utc::now(),
            locale: Locale::En,
        }
    }

    /// Deterministic randomness from `seed`, using the current time.
    pub fn seeded(seed: u64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
            now: Utc::now(),
            locale: Locale::En,
        }
    }

    /// Replaces the locale.
    pub fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = locale;
        self
    }

    /// Replaces the reference time.
    pub fn at(mut self, now: DateTime<Utc>) -> Self {
        self.now = now;
        self
    }
}

impl Default for GenContext {
    fn default() -> Self {
        Self::new()
    }
}
