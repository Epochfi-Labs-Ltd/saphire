use crate::{
    bps_ceil, compute_fixed_rate, derive_period, rate_pnl, year_fraction_days, Calendar,
    FraMathError, Result, Side,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quote {
    pub fixed_mid: u64,
    pub half_spread_bps: u16,
}

impl Quote {
    pub fn rate_for(
        &self,
        side: Side,
    ) -> Result<u64> {
        compute_fixed_rate(self.fixed_mid, self.half_spread_bps, side)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenParams {
    pub initial_margin_bps: u16,
    pub operator_commit_bps: u16,
    pub protocol_fee_bps: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenAmounts {
    pub lock: u64,
    pub commit: u64,
    pub fee: u64,
}

impl OpenAmounts {
    pub fn trader_required(&self) -> Result<u64> {
        self.lock
            .checked_add(self.fee)
            .ok_or(FraMathError::Overflow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fra {
    pub side: Side,
    pub notional: u64,
    pub fixed_rate: u64,
    pub period_start: i64,
    pub period_end: i64,
    pub days: u16,
}

impl Fra {
    pub fn init(
        side: Side,
        notional: u64,
        fixed_rate: u64,
        period_start: i64,
        period_end: i64,
    ) -> Result<Self> {
        Ok(Self {
            side,
            notional,
            fixed_rate,
            period_start,
            period_end,
            days: year_fraction_days(period_start, period_end)?,
        })
    }

    pub fn at_quote<C: Calendar>(
        quote: Quote,
        side: Side,
        notional: u64,
        trade_timestamp: i64,
        offset_months: u8,
        tenor_months: u8,
        calendar: &C,
    ) -> Result<Self> {
        let (period_start, period_end) =
            derive_period(trade_timestamp, offset_months, tenor_months, calendar)?;
        Self::init(
            side,
            notional,
            quote.rate_for(side)?,
            period_start,
            period_end,
        )
    }

    pub fn open_amounts(
        &self,
        params: OpenParams,
    ) -> Result<OpenAmounts> {
        Ok(OpenAmounts {
            lock: bps_ceil(self.notional, params.initial_margin_bps)?,
            commit: bps_ceil(self.notional, params.operator_commit_bps)?,
            fee: bps_ceil(self.notional, params.protocol_fee_bps)?,
        })
    }

    pub fn trader_pnl(
        &self,
        reference_rate: u64,
    ) -> Result<i128> {
        match self.side {
            Side::PayFixed => rate_pnl(self.notional, reference_rate, self.fixed_rate, self.days),
            Side::ReceiveFixed => {
                rate_pnl(self.notional, self.fixed_rate, reference_rate, self.days)
            }
        }
    }

    pub fn settlement(
        &self,
        realised_rate: u64,
        locked_margin: u64,
        committed_reserve: u64,
    ) -> Result<i128> {
        Ok(cap(
            self.trader_pnl(realised_rate)?,
            locked_margin,
            committed_reserve,
        ))
    }

    pub fn early_close(
        &self,
        quote: Quote,
        early_close_fee_bps: u16,
        locked_margin: u64,
        committed_reserve: u64,
    ) -> Result<i128> {
        let close_rate = quote.rate_for(self.side.opposite())?;
        let capped = cap(
            self.trader_pnl(close_rate)?,
            locked_margin,
            committed_reserve,
        );
        let fee = bps_ceil(self.notional, early_close_fee_bps)?;
        capped
            .checked_sub(fee as i128)
            .ok_or(FraMathError::Overflow)
    }
}

fn cap(
    pnl: i128,
    locked_margin: u64,
    committed_reserve: u64,
) -> i128 {
    pnl.clamp(-(locked_margin as i128), committed_reserve as i128)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{days_from_civil, WeekendOnly, SECONDS_PER_DAY};

    const QUOTE: Quote = Quote {
        fixed_mid: 40_200,
        half_spread_bps: 5,
    };

    fn sample(side: Side) -> Fra {
        Fra::init(side, 1_000_000, 40_700, 0, 89 * SECONDS_PER_DAY).unwrap()
    }

    #[test]
    fn at_quote_prices_and_dates() {
        let trade = days_from_civil(2026, 7, 31).unwrap() * SECONDS_PER_DAY;
        let fra =
            Fra::at_quote(QUOTE, Side::PayFixed, 1_000_000, trade, 3, 3, &WeekendOnly).unwrap();
        assert_eq!(fra.fixed_rate, 40_700);
        assert_eq!(
            fra.period_start,
            days_from_civil(2026, 10, 30).unwrap() * SECONDS_PER_DAY
        );
        assert_eq!(fra.days, 91);
    }

    #[test]
    fn sides_mirror_each_other() {
        let pay = sample(Side::PayFixed).trader_pnl(43_000).unwrap();
        let receive = sample(Side::ReceiveFixed).trader_pnl(43_000).unwrap();
        assert!(pay > 0);
        assert_eq!(pay, -receive);
    }

    #[test]
    fn settlement_is_capped_both_ways() {
        let fra = Fra::init(
            Side::PayFixed,
            10u64.pow(12),
            40_700,
            0,
            89 * SECONDS_PER_DAY,
        )
        .unwrap();
        assert_eq!(fra.settlement(43_000, 1, 500_000_000), Ok(500_000_000));
        assert_eq!(
            fra.settlement(0, 20_000_000_000, u64::MAX),
            Ok(-10_061_944_444)
        );
        assert_eq!(fra.settlement(0, 1_000, u64::MAX), Ok(-1_000));
    }

    #[test]
    fn early_close_crosses_the_spread_and_pays_the_fee() {
        let net = sample(Side::PayFixed)
            .early_close(QUOTE, 1, u64::MAX, u64::MAX)
            .unwrap();
        assert_eq!(net, -247 - 100);
    }

    #[test]
    fn invalid_periods_are_rejected() {
        assert_eq!(
            Fra::init(Side::PayFixed, 1, 1, 100, 100),
            Err(FraMathError::InvalidPeriod)
        );
    }
}
