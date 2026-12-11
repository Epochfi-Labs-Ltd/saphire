# Repository skeleton

What is in the repo on `main` today, and what is still planned. Update this page in the same PR that adds, moves or removes a file listed here.

```
Anchor.toml                  toolchain pins, program id, localnet provider (see toolchain.md)
Cargo.toml                   workspace: programs/*, crates/*; release profile
rust-toolchain.toml          Rust pin
rustfmt.toml, clippy.toml    format and lint settings
security.json                security.txt metadata (placeholder values, fill before deploy)
.github/workflows/ci.yml     fmt, build-sbf, clippy, test

crates/fra_math/             pricing, dates, rate index, rounding; no Solana deps, no floats
  src/pricing.rs             Side, compute_fixed_rate, rate_pnl
  src/rounding.rs            bps_ceil and the rounding rule
  src/dates.rs               Calendar, WeekendOnly, derive_period, modified_following, next_business_day, year_fraction_days
  src/index.rs               RateIndex, compound_index, period_rate_from_index
  src/fra.rs                 Fra, Quote, OpenParams, OpenAmounts: the typed API over the free functions
  src/wide.rs                256-bit intermediate for index maths
  src/error.rs               FraMathError
  tests/                     worked_examples.rs (card examples), properties.rs (proptest)

programs/saphire/src/
  lib.rs                     #[program]: one entry per instruction
  constants.rs, error.rs, events.rs
  state/                     one file per account
    config.rs                Config
    operator_data.rs         OperatorData (the OperatorRegistration card)
    market.rs                Market, MarketStatus, CreateMarketParams
    reserve.rs               Reserve
    quote.rs                 Quote
    trader_status.rs         Trader (the Eligibility card)
    trader_margin.rs         TraderMargin
    position.rs              Position, Side, Origin, PositionStatus
    fixing.rs                Fixing
  instructions/              one file per instruction, except where noted
    init_config.rs, update_config.rs                       IX-01, IX-02
    register_operator.rs, deactivate_operator.rs           IX-03, IX-04
    create_market.rs                                       IX-05
    fund_reserve.rs, withdraw_reserve.rs                   IX-06, IX-07
    publish_quote.rs                                       IX-08
    admit_trader.rs, suspend_trader.rs                     IX-09, IX-10
    init_trader_margin.rs                                  IX-11
    deposit_withdraw.rs                                    IX-12 and IX-17 (one context)
    halt_market.rs, resume_market.rs                       IX-13, IX-14
    pause_program.rs, resume_program.rs                    IX-15, IX-16
    open_position.rs                                       IX-18
    open_position_signed.rs                                IX-19
    close_position.rs                                      IX-20
    publish_fixing.rs                                      IX-21
    settle_position.rs                                     IX-22
    unwind_position.rs                                     IX-23
    position_common.rs                                     shared open/close/settle checks and payouts

programs/saphire/tests/      LiteSVM tests against target/deploy/saphire.so (see testing.md)
  fixtures/                  shared helpers, one file per area
  unit/main.rs               test binary; one mod per test file
  unit/test_*.rs             one file per instruction or group

docs/
  requirements.md            Requirements v2: use cases, REQ-01–86
  implementation.md          account and instruction cards
  segment-a.md               Segment A (Market & Reserve) guide
  testing.md                 running tests, fixture API, lifecycle steps
  toolchain.md               pinned versions and setup
  skeleton.md                this page
  issues.md                  initial backlog source for gh issue create
  diagrams/*.svg             README and implementation guide figures
```

## Differences from the implementation guide

The guide's card names don't always match the code, and some cards aren't built yet:

| Card | In code |
| --- | --- |
| `OperatorRegistration` | `OperatorData` (`state/operator_data.rs`) |
| `Eligibility { active }` | `Trader { is_allowed }` (`state/trader_status.rs`) |
| `initialize_config` | `init_config` |
| `Offer`, IX-25 `post_offer`, IX-26 `accept_offer`, IX-27 `cancel_offer` | not built |
| `Quote.epoch` | not built |

## Planned

```
crates/saphire-sdk/          PDA helpers and instruction builders (#12)
keeper/                      settle/unwind cron (#36), daily SOFR print script (#37)
```
