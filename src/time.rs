//! Clock abstraction for testable time-dependent logic.
//!
//! Production code obtains the current time through a [`Clock`] implementation instead of
//! calling [`Timestamp::now`] directly, so tests can inject a controllable clock to drive
//! day-boundary and scheduling behavior deterministically. The controllable clocks,
//! `FakeClock` and `FakeMonotonicClock`, exist in unit tests and behind the `test-util` feature.
//!
//! This is the only module that names the date library: the rest of the crate sees
//! [`Timestamp`], [`PlayerDay`] and [`Zone`], whose persisted text forms are fixed here.

use jiff::{SignedDuration, civil::Date, tz::Offset, tz::TimeZone};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::fmt;
use std::ops::{Add, Sub};
use std::str::FromStr;
#[cfg(any(test, feature = "test-util"))]
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const SECONDS_PER_DAY: i64 = 86_400;

/// Why a text is not a timestamp or a calendar day.
#[derive(Debug, thiserror::Error)]
#[error("invalid date or time {text:?}")]
pub struct ParseTimeError {
    text: String,
    #[source]
    source: Option<jiff::Error>,
}

/// The widest year this build stores is 9999, but profiles written earlier may hold years up
/// to +/-262143: those parse as `min` or `max` so that the profile still loads.
fn parse_saturating<T: FromStr<Err = jiff::Error>>(
    text: &str,
    min: T,
    max: T,
) -> Result<T, ParseTimeError> {
    text.parse().or_else(|source| {
        let beyond_range = || {
            let year_end = text.get(1..)?.find('-')? + 1;
            let year: i64 = text.get(..year_end)?.parse().ok()?;
            format!("2000{}", text.get(year_end..)?).parse::<T>().ok()?;
            match year {
                9999.. => Some(max),
                ..=-9999 => Some(min),
                _ => None,
            }
        };
        beyond_range().ok_or_else(|| ParseTimeError {
            text: text.to_owned(),
            source: Some(source),
        })
    })
}

/// A UTC instant.
///
/// Its text form, used in persisted files, is RFC 3339 with a `Z` suffix and 0, 3, 6 or 9
/// fraction digits, the shortest of these that is exact. Arithmetic saturates at
/// [`Timestamp::MIN`] and [`Timestamp::MAX`].
///
/// # Examples
///
/// ```
/// use helix_trainer::time::Timestamp;
///
/// let start: Timestamp = "2026-01-15T12:00:00.120Z".parse().unwrap();
/// assert_eq!(start.to_string(), "2026-01-15T12:00:00.120Z");
/// assert_eq!(start.plus_days(2).days_since(start), 2);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(jiff::Timestamp);

impl Timestamp {
    /// 1970-01-01T00:00:00Z.
    pub const UNIX_EPOCH: Self = Self(jiff::Timestamp::UNIX_EPOCH);

    /// The earliest representable instant.
    pub const MIN: Self = Self(jiff::Timestamp::MIN);

    /// The latest representable instant.
    pub const MAX: Self = Self(jiff::Timestamp::MAX);

    /// The system wall clock; a clock set outside the supported years reads as the nearest end.
    #[must_use]
    pub fn now() -> Self {
        let now = SystemTime::now();
        jiff::Timestamp::try_from(now).map_or_else(
            |_| {
                if now < SystemTime::UNIX_EPOCH {
                    Self::MIN
                } else {
                    Self::MAX
                }
            },
            Self,
        )
    }

    /// The instant `days` 24-hour days later, or earlier for a negative count.
    #[must_use]
    pub fn plus_days(self, days: i64) -> Self {
        self.shifted(SignedDuration::from_secs(
            days.saturating_mul(SECONDS_PER_DAY),
        ))
    }

    /// Whole 24-hour days from `earlier` to `self`, truncated toward zero.
    #[must_use]
    pub fn days_since(self, earlier: Self) -> i64 {
        self.0.duration_since(earlier.0).as_secs() / SECONDS_PER_DAY
    }

    /// The instant without its fraction of a second.
    #[must_use]
    pub(crate) fn truncated_to_seconds(self) -> Self {
        jiff::Timestamp::from_second(self.0.as_second()).map_or(self, Self)
    }

    /// `YYYYMMDDTHHMMSS` in UTC, for file names.
    pub(crate) fn file_stamp(self) -> String {
        self.0.strftime("%Y%m%dT%H%M%S").to_string()
    }

    fn shifted(self, by: SignedDuration) -> Self {
        let end = if by.is_negative() {
            Self::MIN
        } else {
            Self::MAX
        };
        self.0.checked_add(by).map_or(end, Self)
    }
}

impl Add<Duration> for Timestamp {
    type Output = Self;

    fn add(self, rhs: Duration) -> Self {
        SignedDuration::try_from(rhs).map_or(Self::MAX, |by| self.shifted(by))
    }
}

impl Sub<Duration> for Timestamp {
    type Output = Self;

    fn sub(self, rhs: Duration) -> Self {
        SignedDuration::try_from(rhs).map_or(Self::MIN, |by| self.shifted(-by))
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let nanos = Offset::UTC.to_datetime(self.0).subsec_nanosecond();
        let digits = match nanos {
            0 => 0,
            n if n % 1_000_000 == 0 => 3,
            n if n % 1_000 == 0 => 6,
            _ => 9,
        };
        write!(f, "{:.digits$}", self.0)
    }
}

impl FromStr for Timestamp {
    type Err = ParseTimeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse_saturating(text, jiff::Timestamp::MIN, jiff::Timestamp::MAX).map(Self)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

/// A fixed offset from UTC.
///
/// # Examples
///
/// ```
/// use helix_trainer::time::UtcOffset;
///
/// assert!(UtcOffset::from_hours(14).is_some());
/// assert!(UtcOffset::from_hours(24).is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcOffset(Offset);

impl UtcOffset {
    /// No offset.
    pub const UTC: Self = Self(Offset::UTC);

    /// `hours` east of UTC (negative for west), or `None` for a day or more.
    #[must_use]
    pub fn from_hours(hours: i32) -> Option<Self> {
        if !(-23..=23).contains(&hours) {
            return None;
        }
        Offset::from_seconds(hours * 3600).ok().map(Self)
    }
}

/// A calendar day in the player's local time zone.
///
/// Every "daily" rule (quests, streaks, the daily challenge, scenario history) compares
/// these, never UTC dates. Persisted instants stay UTC and become a `PlayerDay` through
/// [`Clock::day_of`] at read time. Serializes as a `YYYY-MM-DD` string.
///
/// # Examples
///
/// ```
/// use helix_trainer::time::PlayerDay;
///
/// let monday = PlayerDay::from_ymd(2026, 1, 12).unwrap();
/// let tuesday = PlayerDay::from_ymd(2026, 1, 13).unwrap();
/// assert!(tuesday > monday);
/// assert_eq!(tuesday.days_since(monday), 1);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerDay(Date);

impl PlayerDay {
    /// 1970-01-01.
    pub const UNIX_EPOCH: Self = Self(Date::constant(1970, 1, 1));

    /// The player day of year, month and day, or `None` for an impossible date.
    #[must_use]
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        let year = i16::try_from(year).ok()?;
        let month = i8::try_from(month).ok()?;
        let day = i8::try_from(day).ok()?;
        Date::new(year, month, day).ok().map(Self)
    }

    /// The day `days` later, or earlier for a negative count, saturating at the calendar ends.
    #[must_use]
    pub fn plus_days(self, days: i64) -> Self {
        let by = SignedDuration::from_secs(days.saturating_mul(SECONDS_PER_DAY));
        let end = if days < 0 { Date::MIN } else { Date::MAX };
        Self(self.0.checked_add(by).unwrap_or(end))
    }

    /// The position of this day in the calendar, counting 0001-01-01 as day 1.
    #[must_use]
    pub fn day_number(self) -> i32 {
        let origin = Date::constant(0, 12, 31);
        let days = self.0.duration_since(origin).as_secs() / SECONDS_PER_DAY;
        // The calendar spans less than 8 million days.
        i32::try_from(days).unwrap_or(i32::MAX)
    }

    /// The widest honest gap between a stored day and today: UTC+14 to UTC-12 is two days.
    pub const MAX_AHEAD_DAYS: i64 = 2;

    /// `self`, or `today` when `self` lies more than [`Self::MAX_AHEAD_DAYS`] ahead of it.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::time::PlayerDay;
    ///
    /// let today = PlayerDay::from_ymd(2026, 1, 15).unwrap();
    /// let kept = PlayerDay::from_ymd(2026, 1, 17).unwrap();
    /// let clamped = PlayerDay::from_ymd(2026, 1, 18).unwrap();
    /// assert_eq!(kept.clamp_ahead(today), kept);
    /// assert_eq!(clamped.clamp_ahead(today), today);
    /// ```
    #[must_use]
    pub fn clamp_ahead(self, today: Self) -> Self {
        if self.days_since(today) > Self::MAX_AHEAD_DAYS {
            today
        } else {
            self
        }
    }

    /// Days from `earlier` to `self`; negative when `earlier` is later.
    #[must_use]
    pub fn days_since(self, earlier: Self) -> i64 {
        self.0.duration_since(earlier.0).as_secs() / SECONDS_PER_DAY
    }
}

/// The time zone the player's days are counted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// The operating system's local zone; undeterminable zones behave as UTC.
    Local,
    /// A fixed offset from UTC, for tests.
    Fixed(UtcOffset),
}

impl Zone {
    /// UTC.
    pub const UTC: Self = Self::Fixed(UtcOffset::UTC);

    /// The player day of `instant` in this zone.
    #[must_use]
    pub fn day_of(self, instant: Timestamp) -> PlayerDay {
        let offset = match self {
            // ASSUMPTION: the library caches the system zone for 5 minutes, so a zone
            // changed mid-session is picked up that late.
            Self::Local => TimeZone::system().to_offset(instant.0),
            Self::Fixed(offset) => offset.0,
        };
        PlayerDay(offset.to_datetime(instant.0).date())
    }
}

/// An instant together with the zone the player's days are counted in.
///
/// Daily rules take a `Moment` so that "today" and the day of a stored instant are read in
/// one zone; the zone is always named explicitly (`Moment::local` for the system zone).
///
/// # Examples
///
/// ```
/// use helix_trainer::time::{Moment, Timestamp};
///
/// let moment = Moment::local(Timestamp::now());
/// assert_eq!(moment.day(), moment.day_of(moment.instant()));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    instant: Timestamp,
    zone: Zone,
}

impl Moment {
    /// `instant` seen in `zone`.
    #[must_use]
    pub const fn new(instant: Timestamp, zone: Zone) -> Self {
        Self { instant, zone }
    }

    /// `instant` seen in the system's local zone.
    #[must_use]
    pub const fn local(instant: Timestamp) -> Self {
        Self::new(instant, Zone::Local)
    }

    /// The UTC instant.
    #[must_use]
    pub const fn instant(&self) -> Timestamp {
        self.instant
    }

    /// The player day of this moment.
    #[must_use]
    pub fn day(&self) -> PlayerDay {
        self.zone.day_of(self.instant)
    }

    /// The player day of another instant, in this moment's zone.
    #[must_use]
    pub fn day_of(&self, instant: Timestamp) -> PlayerDay {
        self.zone.day_of(instant)
    }
}

impl fmt::Display for PlayerDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for PlayerDay {
    type Err = ParseTimeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // The library also reads date-times and the basic format; a stored day is neither.
        let dashed = text.len() >= 10
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || b"+-".contains(&b))
            && [3, 6]
                .iter()
                .all(|&back| text.as_bytes()[text.len() - back] == b'-');
        if !dashed {
            return Err(ParseTimeError {
                text: text.to_owned(),
                source: None,
            });
        }
        parse_saturating(text, Date::MIN, Date::MAX).map(Self)
    }
}

impl Serialize for PlayerDay {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PlayerDay {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

/// Source of monotonic time for elapsed and timeout logic.
///
/// Unlike [`Clock`] (wall-clock, for day boundaries) this never goes backwards, so
/// sessions measure durations with it; tests inject a `FakeMonotonicClock` instead of sleeping.
///
/// Implementors must guarantee `now()` is non-decreasing and safe to call from any thread.
pub trait MonotonicClock: Send + Sync {
    /// Returns the current monotonic instant.
    fn now(&self) -> Instant;
}

/// [`MonotonicClock`] backed by [`Instant::now`].
///
/// # Examples
///
/// ```
/// use helix_trainer::time::{MonotonicClock, SystemMonotonicClock};
///
/// let clock = SystemMonotonicClock;
/// assert!(clock.now() <= clock.now());
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemMonotonicClock;

impl MonotonicClock for SystemMonotonicClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// [`MonotonicClock`] that only moves when told to, for deterministic timer tests.
///
/// Available in unit tests and behind the `test-util` feature.
///
/// # Examples
///
/// ```
/// use helix_trainer::time::{FakeMonotonicClock, MonotonicClock};
/// use std::time::Duration;
///
/// let clock = FakeMonotonicClock::new();
/// let start = clock.now();
/// clock.advance(Duration::from_secs(5));
/// assert_eq!(clock.now() - start, Duration::from_secs(5));
/// ```
#[cfg(any(test, feature = "test-util"))]
#[cfg_attr(docsrs, doc(cfg(feature = "test-util")))]
#[derive(Debug)]
pub struct FakeMonotonicClock {
    origin: Instant,
    offset: Mutex<Duration>,
}

#[cfg(any(test, feature = "test-util"))]
impl FakeMonotonicClock {
    /// Creates a fake clock anchored at the current real instant.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
            offset: Mutex::new(Duration::ZERO),
        }
    }

    /// Moves the clock forward by `duration`.
    pub fn advance(&self, duration: Duration) {
        *self
            .offset
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += duration;
    }
}

#[cfg(any(test, feature = "test-util"))]
impl Default for FakeMonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "test-util"))]
impl MonotonicClock for FakeMonotonicClock {
    fn now(&self) -> Instant {
        self.origin
            + *self
                .offset
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Source of the current time for application logic.
///
/// Implementors must guarantee `now()` is safe to call from any thread, since long-lived
/// holders of `Arc<dyn Clock>` are shared across tokio tasks. Callers may assume `player_day()`
/// is consistent with `now()` (same instant, seen in the player's local time zone).
pub trait Clock: Send + Sync {
    /// Returns the current UTC time.
    fn now(&self) -> Timestamp;

    /// The zone the player's days are counted in.
    fn zone(&self) -> Zone;

    /// The player's local calendar day at `instant`, in the zone in effect now.
    fn day_of(&self, instant: Timestamp) -> PlayerDay {
        self.zone().day_of(instant)
    }

    /// The player's current local calendar day, derived from [`Clock::now`].
    fn player_day(&self) -> PlayerDay {
        self.day_of(self.now())
    }

    /// The current time as a [`Moment`] in the clock's zone.
    fn moment(&self) -> Moment {
        Moment::new(self.now(), self.zone())
    }
}

/// [`Clock`] implementation backed by the system wall clock.
///
/// # Examples
///
/// ```
/// use helix_trainer::time::{Clock, SystemClock};
///
/// let clock = SystemClock;
/// let _now = clock.now();
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn zone(&self) -> Zone {
        Zone::Local
    }
}

/// [`Clock`] implementation with a manually controlled time, for tests.
///
/// Available in unit tests and behind the `test-util` feature.
///
/// # Examples
///
/// ```
/// use helix_trainer::time::{Clock, FakeClock};
/// use std::time::Duration;
///
/// let clock = FakeClock::at("2026-01-15T12:00:00Z");
/// let before = clock.now();
/// clock.advance(Duration::from_hours(24));
/// assert!(clock.now() > before);
/// ```
#[cfg(any(test, feature = "test-util"))]
#[cfg_attr(docsrs, doc(cfg(feature = "test-util")))]
#[derive(Debug)]
pub struct FakeClock {
    now: Mutex<Timestamp>,
    zone: Mutex<UtcOffset>,
}

#[cfg(any(test, feature = "test-util"))]
impl FakeClock {
    /// Creates a fake clock fixed at the given time.
    pub fn new(now: Timestamp) -> Self {
        Self {
            now: Mutex::new(now),
            zone: Mutex::new(UtcOffset::UTC),
        }
    }

    /// Creates a fake clock fixed at `rfc3339` whose player lives `hours` east of UTC
    /// (negative for west).
    ///
    /// # Panics
    ///
    /// Panics for an invalid timestamp or an offset of a day or more.
    pub fn at_offset(rfc3339: &str, hours: i32) -> Self {
        let clock = Self::at(rfc3339);
        clock.set_utc_offset_hours(hours);
        clock
    }

    /// Moves the player to a zone `hours` east of UTC (negative for west).
    ///
    /// # Panics
    ///
    /// Panics for an offset of a day or more.
    #[expect(
        clippy::expect_used,
        reason = "test clock; the documented panic rejects a bad fixture offset"
    )]
    pub fn set_utc_offset_hours(&self, hours: i32) {
        *self
            .zone
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            UtcOffset::from_hours(hours).expect("offset within a day");
    }

    /// Creates a fake clock fixed at the given RFC 3339 timestamp.
    ///
    /// # Panics
    ///
    /// Panics if `rfc3339` is not a valid RFC 3339 timestamp. Intended for test ergonomics
    /// where a malformed literal is a test bug, not a runtime condition to handle.
    pub fn at(rfc3339: &str) -> Self {
        let now = rfc3339
            .parse()
            .unwrap_or_else(|err| panic!("invalid RFC 3339 timestamp: {err}"));
        Self::new(now)
    }

    /// Sets the clock to the given time.
    pub fn set(&self, now: Timestamp) {
        *self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = now;
    }

    /// Advances the clock by the given duration.
    pub fn advance(&self, duration: Duration) {
        let mut guard = self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = *guard + duration;
    }

    /// Advances the clock by the given number of days.
    pub fn advance_days(&self, days: i64) {
        let mut guard = self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = guard.plus_days(days);
    }
}

#[cfg(any(test, feature = "test-util"))]
impl Clock for FakeClock {
    fn now(&self) -> Timestamp {
        *self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn zone(&self) -> Zone {
        Zone::Fixed(
            *self
                .zone
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_drops_the_fraction_of_a_second() {
        let fraction: Timestamp = "2026-01-15T12:00:05.999999Z".parse().unwrap();

        assert_eq!(
            fraction.truncated_to_seconds().to_string(),
            "2026-01-15T12:00:05Z"
        );
    }

    #[test]
    fn system_clock_now_is_current() {
        let clock = SystemClock;
        let before = Timestamp::now();
        let now = clock.now();
        let after = Timestamp::now();
        assert!(now >= before && now <= after);
    }

    #[test]
    fn fake_clock_at_parses_rfc3339() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        assert_eq!(
            clock.player_day(),
            PlayerDay::from_ymd(2026, 1, 15).unwrap()
        );
    }

    #[test]
    fn fake_clock_advance_days_moves_today() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        clock.advance_days(1);
        assert_eq!(
            clock.player_day(),
            PlayerDay::from_ymd(2026, 1, 16).unwrap()
        );
    }

    #[test]
    fn fake_clock_zone_decides_the_player_day() {
        let west = FakeClock::at_offset("2026-01-16T00:30:00Z", -8);
        let east = FakeClock::at_offset("2026-01-15T23:30:00Z", 9);

        assert_eq!(west.player_day(), PlayerDay::from_ymd(2026, 1, 15).unwrap());
        assert_eq!(east.player_day(), PlayerDay::from_ymd(2026, 1, 16).unwrap());
    }

    #[test]
    fn a_dst_length_day_is_still_one_day() {
        let day = |d| PlayerDay::from_ymd(2026, 3, d).unwrap();
        assert_eq!(day(9).days_since(day(8)), 1);
    }

    #[test]
    fn player_day_serializes_as_a_plain_date() {
        let day = PlayerDay::from_ymd(2026, 1, 15).unwrap();
        assert_eq!(serde_json::to_string(&day).unwrap(), "\"2026-01-15\"");
        assert_eq!(
            serde_json::from_str::<PlayerDay>("\"2026-01-15\"").unwrap(),
            day
        );
    }

    #[test]
    fn fake_clock_set_overrides_time() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let new_time: Timestamp = "2027-06-01T00:00:00Z".parse().unwrap();
        clock.set(new_time);
        assert_eq!(clock.now(), new_time);
    }

    #[test]
    fn timestamp_text_uses_the_shortest_exact_group_of_fraction_digits() {
        for text in [
            "2026-01-15T12:00:00Z",
            "2026-01-15T12:00:00.120Z",
            "2026-01-15T12:00:00.000120Z",
            "2026-01-15T12:00:00.000000120Z",
            "1969-12-31T23:59:59.250Z",
        ] {
            assert_eq!(text.parse::<Timestamp>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn years_beyond_the_calendar_load_as_its_ends() {
        let early = "-262143-01-01T00:00:00Z";
        let late = "+262142-12-31T23:59:59.999999999Z";
        assert_eq!(early.parse::<Timestamp>().unwrap(), Timestamp::MIN);
        assert_eq!(late.parse::<Timestamp>().unwrap(), Timestamp::MAX);
        let day: PlayerDay = "+262142-12-31".parse().unwrap();
        assert_eq!(day, PlayerDay(Date::MAX));
    }

    #[test]
    fn malformed_text_is_rejected_whatever_its_year() {
        for text in ["", "+262142", "+262142-13-01T00:00:00Z", "2026-02-30"] {
            assert!(text.parse::<Timestamp>().is_err(), "{text}");
            assert!(text.parse::<PlayerDay>().is_err(), "{text}");
        }
    }

    #[test]
    fn a_stored_day_is_a_plain_dashed_date() {
        for text in [
            "2026-01-15T10:00:00",
            "20260115",
            "2026-01-15[u-ca=iso8601]",
        ] {
            assert!(text.parse::<PlayerDay>().is_err(), "{text}");
        }
    }

    #[test]
    fn day_differences_truncate_toward_zero() {
        let start: Timestamp = "2026-01-15T12:00:00Z".parse().unwrap();
        let almost_two_days = start + Duration::from_secs(2 * 86_400 - 1);
        assert_eq!(almost_two_days.days_since(start), 1);
        assert_eq!(start.days_since(almost_two_days), -1);
    }

    #[test]
    fn day_number_counts_from_the_first_day_of_year_one() {
        assert_eq!(PlayerDay::from_ymd(1, 1, 1).unwrap().day_number(), 1);
        assert_eq!(PlayerDay::UNIX_EPOCH.day_number(), 719_163);
    }

    #[test]
    fn arithmetic_and_zones_saturate_at_the_calendar_ends() {
        assert_eq!(Timestamp::MAX.plus_days(1), Timestamp::MAX);
        assert_eq!(Timestamp::MIN.plus_days(i64::MIN), Timestamp::MIN);
        assert_eq!(Timestamp::MAX + Duration::MAX, Timestamp::MAX);
        assert_eq!(Timestamp::MIN - Duration::from_secs(1), Timestamp::MIN);
        let east = Zone::Fixed(UtcOffset::from_hours(14).unwrap());
        assert!(east.day_of(Timestamp::MAX) <= PlayerDay(Date::MAX));
    }
}
