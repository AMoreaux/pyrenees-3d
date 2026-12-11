//! Live weather without a server: the grid cells, the 1 h cache per cell
//! (the same for visitors and signed-in users, kept by the viewer in
//! `localStorage`), the throttle, and which values the scene and the model
//! use — fresh data, the last cache (with its age), or « Beau froid »
//! when nothing was ever fetched and the API is unreachable.
//!
//! Pure: every time is passed in (ms since the epoch). Throttle rules:
//! * a cell is fetched only after the reference point has stayed in it for
//!   [`DWELL_MS`] (no fetch while flying across the map), and only when its
//!   cache is missing or older than [`TTL_MS`];
//! * one request at a time; at most [`MAX_PER_MINUTE`] started in any 60 s;
//! * after a failure the cell waits [`RETRY_MS`] (5, 10, 20, then 60 min)
//!   before the next attempt: no retry storm;
//! * a request never answered is forgotten after [`TIMEOUT_MS`] + 5 s.

use serde::{Deserialize, Serialize};

use super::openmeteo::{CellValues, Reading};
use super::scenario::ScenarioId;

/// Cell size, degrees (≈ 11 km N–S × 8 km E–W here; the Maladeta extract
/// spans 3 × 3 cells). Open-Meteo's models are 1–11 km: a finer cell would
/// fetch the same values more often.
pub const CELL_DEG: f64 = 0.1;
/// Cache validity (page: « cache 1 h par cellule »).
pub const TTL_MS: f64 = 3_600_000.0;
/// The reference point must stay this long in a new cell before a fetch.
pub const DWELL_MS: f64 = 1_500.0;
/// Hard cap of requests started per rolling minute (the free tier allows
/// 600; one family never comes close).
pub const MAX_PER_MINUTE: usize = 6;
/// Back-off after the 1st, 2nd, 3rd and later failures of a cell.
pub const RETRY_MS: [f64; 4] = [300_000.0, 600_000.0, 1_200_000.0, 3_600_000.0];
/// Request timeout (the viewer aborts it).
pub const TIMEOUT_MS: u32 = 8_000;
/// Cells kept in the cache.
pub const MAX_ENTRIES: usize = 12;
/// `localStorage` key of the cache, and its format version.
pub const CACHE_STORAGE_KEY: &str = "pyren3d.meteo.cache.v1";
pub const CACHE_VERSION: u32 = 1;

/// A grid cell: `floor(lat / 0,1)`, `floor(lon / 0,1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellKey {
    pub lat_i: i32,
    pub lon_i: i32,
}

impl CellKey {
    pub fn of(lat: f64, lon: f64) -> Self {
        Self {
            // The epsilon keeps 42,70 in cell 427 (42,7 / 0,1 = 426,999…).
            lat_i: (lat / CELL_DEG + 1e-9).floor() as i32,
            lon_i: (lon / CELL_DEG + 1e-9).floor() as i32,
        }
    }

    /// Centre of the cell, (lat, lon): where it is asked.
    pub fn center(self) -> (f64, f64) {
        (
            (f64::from(self.lat_i) + 0.5) * CELL_DEG,
            (f64::from(self.lon_i) + 0.5) * CELL_DEG,
        )
    }
}

/// One cached answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CacheEntry {
    pub cell: CellKey,
    pub fetched_at_ms: f64,
    pub reading: Reading,
}

impl CacheEntry {
    /// Younger than 1 h (and not from the future beyond a minute of skew).
    pub fn fresh(&self, now_ms: f64) -> bool {
        let age = now_ms - self.fetched_at_ms;
        age < TTL_MS && age > -60_000.0
    }

    pub fn age_s(&self, now_ms: f64) -> f64 {
        ((now_ms - self.fetched_at_ms) / 1_000.0).max(0.0)
    }
}

/// The cache as stored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    pub version: u32,
    pub entries: Vec<CacheEntry>,
}

impl Cache {
    /// Tolerant: missing, broken or older formats give an empty cache.
    pub fn from_json(text: Option<&str>) -> Cache {
        text.and_then(|t| serde_json::from_str::<Cache>(t).ok())
            .filter(|c| c.version == CACHE_VERSION)
            .unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        let stored = Cache {
            version: CACHE_VERSION,
            entries: self.entries.clone(),
        };
        serde_json::to_string(&stored).unwrap_or_default()
    }

    pub fn get(&self, cell: CellKey) -> Option<&CacheEntry> {
        self.entries.iter().find(|e| e.cell == cell)
    }

    /// The most recently fetched entry, any cell.
    pub fn latest(&self) -> Option<&CacheEntry> {
        self.entries
            .iter()
            .max_by(|a, b| a.fetched_at_ms.total_cmp(&b.fetched_at_ms))
    }

    /// Replaces the cell's entry; beyond [`MAX_ENTRIES`] the oldest goes.
    pub fn put(&mut self, entry: CacheEntry) {
        self.entries.retain(|e| e.cell != entry.cell);
        self.entries.push(entry);
        while self.entries.len() > MAX_ENTRIES {
            if let Some(oldest) = self
                .entries
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.fetched_at_ms.total_cmp(&b.1.fetched_at_ms))
                .map(|(i, _)| i)
            {
                self.entries.remove(oldest);
            }
        }
    }
}

/// Request bookkeeping.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Throttle {
    /// Start times of the requests of the last minute.
    starts: Vec<f64>,
    /// Per cell: consecutive failures and the next allowed attempt.
    failures: Vec<(CellKey, u32, f64)>,
    in_flight: Option<(CellKey, f64)>,
}

impl Throttle {
    pub fn in_flight(&self) -> Option<CellKey> {
        self.in_flight.map(|(c, _)| c)
    }

    /// May a request for `cell` start now?
    pub fn may_fetch(&self, cell: CellKey, now_ms: f64) -> bool {
        let recent = self
            .starts
            .iter()
            .filter(|&&t| now_ms - t < 60_000.0)
            .count();
        let waiting = self
            .failures
            .iter()
            .any(|&(c, _, next)| c == cell && now_ms < next);
        self.in_flight.is_none() && recent < MAX_PER_MINUTE && !waiting
    }

    pub fn start(&mut self, cell: CellKey, now_ms: f64) {
        self.starts.retain(|&t| now_ms - t < 60_000.0);
        self.starts.push(now_ms);
        self.in_flight = Some((cell, now_ms));
    }

    /// A request ended (or was given up).
    pub fn done(&mut self, cell: CellKey, now_ms: f64, ok: bool) {
        if self.in_flight.is_some_and(|(c, _)| c == cell) {
            self.in_flight = None;
        }
        if ok {
            self.failures.retain(|&(c, _, _)| c != cell);
            return;
        }
        let n = self
            .failures
            .iter()
            .find(|&&(c, _, _)| c == cell)
            .map_or(0, |&(_, n, _)| n);
        let wait = RETRY_MS[(n as usize).min(RETRY_MS.len() - 1)];
        self.failures.retain(|&(c, _, _)| c != cell);
        self.failures.push((cell, n + 1, now_ms + wait));
    }

    /// Forgets a request that never answered.
    pub fn expire(&mut self, now_ms: f64) -> Option<CellKey> {
        let (cell, at) = self.in_flight?;
        (now_ms - at > f64::from(TIMEOUT_MS) + 5_000.0).then(|| {
            self.done(cell, now_ms, false);
            cell
        })
    }

    /// Next allowed attempt for a cell after failures, if waiting.
    pub fn retry_at(&self, cell: CellKey) -> Option<f64> {
        self.failures
            .iter()
            .find(|&&(c, _, _)| c == cell)
            .map(|&(_, _, t)| t)
    }

    /// Requests started in the last minute.
    pub fn started_last_minute(&self, now_ms: f64) -> usize {
        self.starts
            .iter()
            .filter(|&&t| now_ms - t < 60_000.0)
            .count()
    }
}

/// « Du jour » or a scenario (choice 6.8: live by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Live,
    Scenario(ScenarioId),
}

/// `localStorage` key of the choice (remembered like the other settings).
pub const CHOICE_STORAGE_KEY: &str = "pyren3d.meteo.choix.v1";

impl Choice {
    pub fn stored_value(self) -> String {
        match self {
            Choice::Live => "live".into(),
            Choice::Scenario(s) => format!("scenario:{}", s.key()),
        }
    }

    /// From storage or a hook; anything unknown is « Du jour ».
    pub fn parse(text: Option<&str>) -> Choice {
        match text.map(str::trim) {
            Some(t) => t
                .strip_prefix("scenario:")
                .or(Some(t))
                .and_then(ScenarioId::from_key)
                .map_or(Choice::Live, Choice::Scenario),
            None => Choice::Live,
        }
    }
}

/// Where the values in use come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// The cell's answer, younger than 1 h.
    Live {
        fetched_at_ms: f64,
        age_s: f64,
    },
    /// An older answer (offline, failure, or a refresh under way), or the
    /// latest answer of another cell when this one has none.
    Cached {
        fetched_at_ms: f64,
        age_s: f64,
        other_cell: bool,
    },
    Scenario(ScenarioId),
    /// Nothing cached and the API unreachable: « Beau froid ».
    Fallback,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::Live { .. } => "live",
            Source::Cached { .. } => "cached",
            Source::Scenario(_) => "scenario",
            Source::Fallback => "fallback",
        }
    }
}

/// The values in use and their source. `Copy`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    pub values: CellValues,
    pub source: Source,
}

/// The whole live-weather state.
#[derive(Clone, Debug, Default)]
pub struct Meteo {
    pub choice: Choice,
    pub cache: Cache,
    pub throttle: Throttle,
    /// Forced by the debug hook, or `navigator.onLine` false.
    pub offline: bool,
    pub last_error: Option<String>,
    /// The cell of the reference point and since when.
    dwell: Option<(CellKey, f64)>,
    pub fetches: u32,
    pub failures: u32,
}

impl Meteo {
    pub fn new(choice: Choice, cache: Cache) -> Self {
        Self {
            choice,
            cache,
            ..Self::default()
        }
    }

    /// Once per frame (cheap, no allocation unless a request starts): the
    /// cell to fetch now, if any. Offline, a due attempt fails at once
    /// (same back-off). Scenarios fetch nothing.
    pub fn poll(&mut self, now_ms: f64, cell: CellKey) -> Option<CellKey> {
        if let Some(c) = self.throttle.expire(now_ms) {
            self.failed(c, "délai dépassé".into());
        }
        match self.dwell {
            Some((c, _)) if c == cell => {}
            _ => self.dwell = Some((cell, now_ms)),
        }
        if self.choice != Choice::Live {
            return None;
        }
        let since = self.dwell.map_or(now_ms, |(_, t)| t);
        let fresh = self.cache.get(cell).is_some_and(|e| e.fresh(now_ms));
        if fresh || now_ms - since < DWELL_MS || !self.throttle.may_fetch(cell, now_ms) {
            return None;
        }
        self.throttle.start(cell, now_ms);
        if self.offline {
            self.throttle.done(cell, now_ms, false);
            self.failures += 1;
            self.last_error = Some("hors ligne".into());
            return None;
        }
        self.fetches += 1;
        Some(cell)
    }

    fn failed(&mut self, cell: CellKey, error: String) {
        let _ = cell;
        self.failures += 1;
        self.last_error = Some(error);
    }

    /// The answer of a request started by [`Meteo::poll`] (or injected).
    /// True when the cache changed (the viewer then stores it).
    pub fn on_result(
        &mut self,
        now_ms: f64,
        cell: CellKey,
        result: Result<Reading, String>,
    ) -> bool {
        match result {
            Ok(reading) => {
                self.throttle.done(cell, now_ms, true);
                self.last_error = None;
                self.cache.put(CacheEntry {
                    cell,
                    fetched_at_ms: now_ms,
                    reading,
                });
                true
            }
            Err(e) => {
                self.throttle.done(cell, now_ms, false);
                self.failed(cell, e);
                false
            }
        }
    }

    /// The values for the scene and the model at `cell`. `None` while the
    /// first answer is awaited (neutral: no weather effect yet).
    pub fn resolve(&self, now_ms: f64, cell: CellKey) -> Option<Resolved> {
        if let Choice::Scenario(id) = self.choice {
            return Some(Resolved {
                values: id.scenario().values,
                source: Source::Scenario(id),
            });
        }
        if let Some(e) = self.cache.get(cell) {
            let source = if e.fresh(now_ms) {
                Source::Live {
                    fetched_at_ms: e.fetched_at_ms,
                    age_s: e.age_s(now_ms),
                }
            } else {
                Source::Cached {
                    fetched_at_ms: e.fetched_at_ms,
                    age_s: e.age_s(now_ms),
                    other_cell: false,
                }
            };
            return Some(Resolved {
                values: e.reading.now,
                source,
            });
        }
        if let Some(e) = self.cache.latest() {
            return Some(Resolved {
                values: e.reading.now,
                source: Source::Cached {
                    fetched_at_ms: e.fetched_at_ms,
                    age_s: e.age_s(now_ms),
                    other_cell: true,
                },
            });
        }
        (self.offline || self.last_error.is_some()).then(|| Resolved {
            values: ScenarioId::BeauFroid.scenario().values,
            source: Source::Fallback,
        })
    }

    /// The forecast of the cell in use (US-28's Sac banner), if live.
    pub fn forecast(&self, cell: CellKey) -> Option<&Reading> {
        (self.choice == Choice::Live)
            .then(|| self.cache.get(cell).or_else(|| self.cache.latest()))
            .flatten()
            .map(|e| &e.reading)
    }
}

#[cfg(test)]
mod tests {
    use super::super::openmeteo::parse;
    use super::super::openmeteo::tests::SAMPLE;
    use super::*;

    const T0: f64 = 1_796_998_500_000.0;
    const MIN: f64 = 60_000.0;

    fn cell() -> CellKey {
        CellKey::of(42.66, 0.64)
    }

    fn reading() -> Reading {
        parse(SAMPLE, 3).unwrap()
    }

    #[test]
    fn cells_of_a_tenth_of_a_degree() {
        let c = cell();
        assert_eq!((c.lat_i, c.lon_i), (426, 6));
        let (lat, lon) = c.center();
        assert!((lat - 42.65).abs() < 1e-9 && (lon - 0.65).abs() < 1e-9);
        assert_eq!(CellKey::of(42.6999, 0.6999), c);
        assert_eq!(CellKey::of(42.70, 0.64).lat_i, 427);
        assert_eq!(CellKey::of(42.60, 0.60), c);
        assert_ne!(CellKey::of(42.66, 0.70), c);
        assert_eq!(
            CellKey::of(-0.05, -0.05),
            CellKey {
                lat_i: -1,
                lon_i: -1
            }
        );
    }

    #[test]
    fn cache_validity_one_hour_and_storage_round_trip() {
        let e = CacheEntry {
            cell: cell(),
            fetched_at_ms: T0,
            reading: reading(),
        };
        assert!(e.fresh(T0));
        assert!(e.fresh(T0 + 59.0 * MIN));
        assert!(!e.fresh(T0 + 60.0 * MIN));
        assert!(!e.fresh(T0 - 2.0 * MIN), "from the future");
        assert_eq!(e.age_s(T0 + 90_000.0), 90.0);
        let mut cache = Cache::default();
        cache.put(e.clone());
        let back = Cache::from_json(Some(&cache.to_json()));
        // serde_json reads floats back to within an ulp.
        assert_eq!(back.entries.len(), 1);
        let b = &back.entries[0];
        assert_eq!((b.cell, b.fetched_at_ms), (e.cell, e.fetched_at_ms));
        assert_eq!(b.reading.forecast.len(), e.reading.forecast.len());
        assert!((b.reading.now.recent_snow_cm - e.reading.now.recent_snow_cm).abs() < 1e-12);
        assert_eq!(b.reading.now.t_c, e.reading.now.t_c);
        assert!(Cache::from_json(Some("not json")).entries.is_empty());
        assert!(Cache::from_json(Some(r#"{"version":0,"entries":[]}"#))
            .entries
            .is_empty());
        assert!(Cache::from_json(None).entries.is_empty());
    }

    #[test]
    fn cache_keeps_one_entry_per_cell_and_evicts_the_oldest() {
        let mut cache = Cache::default();
        for k in 0..(MAX_ENTRIES as i32 + 3) {
            cache.put(CacheEntry {
                cell: CellKey { lat_i: k, lon_i: 0 },
                fetched_at_ms: T0 + f64::from(k),
                reading: reading(),
            });
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(cache.get(CellKey { lat_i: 0, lon_i: 0 }).is_none());
        assert!(cache
            .get(CellKey {
                lat_i: 14,
                lon_i: 0
            })
            .is_some());
        cache.put(CacheEntry {
            cell: CellKey {
                lat_i: 14,
                lon_i: 0,
            },
            fetched_at_ms: T0 + 100.0,
            reading: reading(),
        });
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert_eq!(cache.latest().unwrap().fetched_at_ms, T0 + 100.0);
    }

    #[test]
    fn fetch_after_the_dwell_once_per_hour_per_cell() {
        let mut m = Meteo::default();
        assert_eq!(m.poll(T0, cell()), None, "dwell");
        assert_eq!(m.poll(T0 + 1_000.0, cell()), None);
        assert_eq!(m.poll(T0 + 1_600.0, cell()), Some(cell()));
        // In flight: nothing else starts, even for another cell.
        assert_eq!(m.poll(T0 + 2_000.0, cell()), None);
        assert!(m.on_result(T0 + 2_500.0, cell(), Ok(reading())));
        // Fresh: no fetch for the rest of the hour, whatever the frames.
        for k in 0..3_000 {
            assert_eq!(m.poll(T0 + 3_000.0 + f64::from(k) * 1_000.0, cell()), None);
        }
        assert_eq!(m.poll(T0 + 2_500.0 + 59.0 * MIN, cell()), None);
        assert_eq!(m.poll(T0 + 2_500.0 + 61.0 * MIN, cell()), Some(cell()));
        assert_eq!(m.fetches, 2);
    }

    #[test]
    fn flying_across_cells_does_not_fetch() {
        let mut m = Meteo::default();
        for k in 0..100 {
            let c = CellKey {
                lat_i: 426 + (k % 3),
                lon_i: 5 + (k % 2),
            };
            assert_eq!(m.poll(T0 + f64::from(k) * 500.0, c), None);
        }
    }

    #[test]
    fn at_most_six_requests_per_minute() {
        let mut m = Meteo::default();
        let mut started = 0;
        let mut t = T0;
        for k in 0..40 {
            let c = CellKey { lat_i: k, lon_i: 0 };
            m.poll(t, c);
            t += 1_600.0;
            if m.poll(t, c).is_some() {
                started += 1;
                m.on_result(t + 100.0, c, Ok(reading()));
            }
            t += 200.0;
        }
        // 40 cells in 72 s: six in the first minute, then the window slides.
        assert!(started <= 2 * MAX_PER_MINUTE, "{started}");
        assert!(m.throttle.started_last_minute(t) <= MAX_PER_MINUTE);
    }

    #[test]
    fn failures_back_off_5_10_20_60_min() {
        let mut m = Meteo::default();
        m.poll(T0, cell());
        let mut t = T0 + 2_000.0;
        let mut attempts = Vec::new();
        while t < T0 + 200.0 * MIN {
            if m.poll(t, cell()).is_some() {
                attempts.push(((t - T0) / MIN).round());
                m.on_result(t, cell(), Err("HTTP 503".into()));
            }
            t += 1_000.0;
        }
        assert_eq!(attempts, vec![0.0, 5.0, 15.0, 35.0, 95.0, 155.0]);
        assert_eq!(m.last_error.as_deref(), Some("HTTP 503"));
    }

    #[test]
    fn a_request_never_answered_is_given_up() {
        let mut m = Meteo::default();
        m.poll(T0, cell());
        assert!(m.poll(T0 + 2_000.0, cell()).is_some());
        assert_eq!(m.poll(T0 + 10_000.0, cell()), None);
        assert_eq!(m.poll(T0 + 16_000.0, cell()), None);
        assert_eq!(m.throttle.in_flight(), None);
        assert_eq!(m.last_error.as_deref(), Some("délai dépassé"));
        assert_eq!(
            m.throttle.retry_at(cell()),
            Some(T0 + 16_000.0 + RETRY_MS[0])
        );
    }

    /// Offline order: this cell's cache (with its age) → another cell's →
    /// « Beau froid » with a message; loading shows nothing.
    #[test]
    fn offline_fallback_order() {
        let mut m = Meteo::default();
        assert_eq!(m.resolve(T0, cell()), None, "loading: neutral");
        m.offline = true;
        m.poll(T0, cell());
        assert_eq!(m.poll(T0 + 2_000.0, cell()), None);
        assert_eq!(m.last_error.as_deref(), Some("hors ligne"));
        let r = m.resolve(T0 + 2_000.0, cell()).unwrap();
        assert_eq!(r.source, Source::Fallback);
        assert_eq!(r.values, ScenarioId::BeauFroid.scenario().values);
        // Another cell's answer exists: it is used, marked.
        let other = CellKey {
            lat_i: 425,
            lon_i: 6,
        };
        m.cache.put(CacheEntry {
            cell: other,
            fetched_at_ms: T0 - 30.0 * MIN,
            reading: reading(),
        });
        let r = m.resolve(T0, cell()).unwrap();
        assert!(
            matches!(r.source, Source::Cached { other_cell: true, age_s, .. } if age_s == 1_800.0)
        );
        // This cell's own old answer wins, marked with its age.
        m.cache.put(CacheEntry {
            cell: cell(),
            fetched_at_ms: T0 - 3.0 * 60.0 * MIN,
            reading: reading(),
        });
        let r = m.resolve(T0, cell()).unwrap();
        assert!(
            matches!(r.source, Source::Cached { other_cell: false, age_s, .. } if age_s == 10_800.0)
        );
        // Fresh: live.
        m.offline = false;
        m.on_result(T0, cell(), Ok(reading()));
        let r = m.resolve(T0 + MIN, cell()).unwrap();
        assert!(matches!(r.source, Source::Live { age_s, .. } if age_s == 60.0));
    }

    #[test]
    fn scenarios_fetch_nothing_and_choices_are_stored() {
        let mut m = Meteo::new(Choice::Scenario(ScenarioId::Pluie), Cache::default());
        for k in 0..10 {
            assert_eq!(m.poll(T0 + f64::from(k) * 1_000.0, cell()), None);
        }
        let r = m.resolve(T0, cell()).unwrap();
        assert_eq!(r.source, Source::Scenario(ScenarioId::Pluie));
        assert_eq!(r.values.rain_mm_h, 4.4);
        for c in [Choice::Live, Choice::Scenario(ScenarioId::Neige)] {
            assert_eq!(Choice::parse(Some(&c.stored_value())), c);
        }
        assert_eq!(
            Choice::parse(Some("neige")),
            Choice::Scenario(ScenarioId::Neige)
        );
        assert_eq!(Choice::parse(Some("tempête")), Choice::Live);
        assert_eq!(Choice::parse(None), Choice::Live);
        // Back to live: the dwell already ran, the fetch starts.
        m.choice = Choice::Live;
        assert_eq!(m.poll(T0 + 20_000.0, cell()), Some(cell()));
        assert!(m.forecast(cell()).is_none());
    }
}
