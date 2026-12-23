//! Unit-carrying fraction types for time, progress and efficiency values.

/// A fraction in `0.0..=1.0` (not a percentage).
///
/// Distinguishes "fraction of the time limit used" from the 0-100 percentages
/// shown in the UI; convert explicitly with [`Ratio::as_percent`].
///
/// # Examples
///
/// ```
/// use helix_trainer::minigame::Ratio;
///
/// assert_eq!(Ratio::new(1.7), Ratio::ONE);
/// assert_eq!(Ratio::new(-0.2), Ratio::ZERO);
/// assert_eq!(Ratio::new(0.456).as_percent(), 46);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Ratio(f64);

impl Ratio {
    /// No part of the whole.
    pub const ZERO: Self = Self(0.0);
    /// The whole.
    pub const ONE: Self = Self(1.0);

    /// Clamps `value` into `0.0..=1.0`; NaN (e.g. `0.0 / 0.0` for an empty limit) becomes
    /// [`Ratio::ONE`], since a zero-length limit is already exhausted.
    #[must_use]
    pub fn new(value: f64) -> Self {
        if value.is_nan() {
            Self::ONE
        } else {
            Self(value.clamp(0.0, 1.0))
        }
    }

    /// The fraction as a float in `0.0..=1.0`.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }

    /// The fraction as a whole percentage in `0..=100`, rounded to nearest.
    #[must_use]
    pub fn as_percent(self) -> u8 {
        // `round_percent` clamps to 0..=100, so the conversion cannot fail
        u8::try_from(crate::numeric::round_percent(self.0)).unwrap_or(100)
    }
}

/// How close an attempt came to the optimal action count, in `0.0..=1.0`
/// (optimal divided by actual).
///
/// A type of its own, so that it cannot change places with the time [`Ratio`]:
///
/// ```
/// use helix_trainer::learning::AttemptOutcome;
/// use helix_trainer::minigame::{Efficiency, PerformanceTier, Ratio};
///
/// let tier = PerformanceTier::from_metrics(
///     AttemptOutcome::Succeeded,
///     Efficiency::OPTIMAL,
///     Ratio::new(0.2),
/// );
/// assert_eq!(tier, PerformanceTier::Perfect);
/// ```
///
/// ```compile_fail
/// use helix_trainer::learning::AttemptOutcome;
/// use helix_trainer::minigame::{Efficiency, PerformanceTier, Ratio};
///
/// PerformanceTier::from_metrics(
///     AttemptOutcome::Succeeded,
///     Ratio::new(0.2),
///     Efficiency::OPTIMAL,
/// );
/// ```
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Efficiency(f64);

impl Efficiency {
    /// Nothing gained, as for a failed attempt.
    pub const ZERO: Self = Self(0.0);
    /// No action beyond the optimal count.
    pub const OPTIMAL: Self = Self(1.0);

    /// Clamps `value` into `0.0..=1.0`; NaN becomes [`Efficiency::ZERO`], so an undefined
    /// quotient earns nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::Efficiency;
    ///
    /// assert_eq!(Efficiency::new(1.7), Efficiency::OPTIMAL);
    /// assert_eq!(Efficiency::new(f64::NAN), Efficiency::ZERO);
    /// ```
    #[must_use]
    pub fn new(value: f64) -> Self {
        if value.is_nan() {
            Self::ZERO
        } else {
            Self(value.clamp(0.0, 1.0))
        }
    }

    /// The fraction as a float in `0.0..=1.0`.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }
}
