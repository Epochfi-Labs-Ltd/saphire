use core::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FraMathError {
    /// A result or intermediate does not fit its type.
    Overflow,
    /// `mid − spread` would go below zero.
    RateUnderflow,
    /// `end <= start`, or the period is longer than `u16::MAX` days.
    InvalidPeriod,
    /// A date is outside the supported range (years 1..=9999).
    DateOutOfRange,
    /// Tenor of zero months.
    ZeroTenor,
    /// An index is zero, or the end index is below the start index.
    InvalidIndex,
    /// Zero days where at least one is required.
    ZeroDays,
}

impl fmt::Display for FraMathError {
    fn fmt(
        &self,
        formatter: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        let message = match self {
            Self::Overflow => "arithmetic overflow",
            Self::RateUnderflow => "spread is larger than the mid rate",
            Self::InvalidPeriod => "period end must be after start and within u16::MAX days",
            Self::DateOutOfRange => "date outside supported range",
            Self::ZeroTenor => "tenor must be at least one month",
            Self::InvalidIndex => "index must be non-zero and must not decrease",
            Self::ZeroDays => "days must be greater than zero",
        };
        formatter.write_str(message)
    }
}
