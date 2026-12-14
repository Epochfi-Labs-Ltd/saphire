# FRA lifecycle

This page follows one forward rate agreement from market setup to the final withdrawal, using what the deployed program does today. For each step it lists who signs, what is checked, and where the USDC sits. The numbers are from the devnet market (SOFR / test USDC, 3×6) and match the `lifecycle` scenario in [devnet-report.md](devnet-report.md).

The design for the full v1 (offers and daily rate prints) is in the README's [order lifecycle](../README.md#order-lifecycle) and in [requirements.md](requirements.md). Where it differs from today's program, this page says so.

![Order state machine](diagrams/state-machine.svg)

## Who does what

| Actor | Signs |
| --- | --- |
| Admin (`Config.authority`) | `init_config`, `update_config`, `register_operator`, `deactivate_operator`, `pause_program`, `resume_program` |
| Operator | `create_market`, `fund_reserve`, `withdraw_reserve`, `publish_quote`, `admit_trader`, `halt_market`, `resume_market`, `publish_fixing`, and the co-signature on `open_position_signed` |
| Trader | `init_trader_margin`, `deposit_margin`, `withdraw_margin`, `open_position`, `open_position_signed`, `close_position` |
| Anyone (keeper) | `settle_position`, `unwind_position` |

## The market used below

| Parameter | Value |
| --- | --- |
| Benchmark, mint | SOFR, test USDC (6 decimals) |
| Start offset, tenor | 3 months, 3 months (a 3×6 FRA) |
| Day count | ACT/360, dates rolled Modified Following over weekends |
| Initial margin, operator commit | 200 bp each (2% of notional) |
| Notional | 10,000 to 5,000,000 |
| Quote validity, fixing grace | 24 hours, 5 days |
| Max half-spread | 10 bp |

Rates are scaled 10⁴ per percent (4.07% = 40,700); amounts are in USDC base units.

## 1. Setup (admin and operator, once)

| Step | Instruction | Signer | Effect |
| --- | --- | --- | --- |
| 1 | `init_config` | admin | Config with protocol fee, rate ceiling (25%) and fee vault |
| 2 | `register_operator` | admin + operator | `OperatorData { active }` for the operator |
| 3 | `create_market` | operator | Market, Reserve and the reserve vault; the operator is recorded as the market's only operator |
| 4 | `fund_reserve` 2,000,000 | operator | USDC from the operator's wallet to the reserve vault; `reserve.balance` += amount |

Refused: a second `init_config`, registration by anyone but the admin, a duplicate market, zero margin or commit bps, `min_notional ≥ max_notional`, funding with a mint other than the market's, funding a market you don't operate.

## 2. Trader onboarding

| Step | Instruction | Signer | Effect |
| --- | --- | --- | --- |
| 5 | `admit_trader` | operator | `Trader { is_allowed }` eligibility record for (market, trader) |
| 6 | `init_trader_margin` | trader | TraderMargin and its vault for (market, trader) |
| 7 | `deposit_margin` 100,000 | trader | USDC from the trader's wallet to the margin vault; `balance` += amount |

The eligibility record is created but not yet checked when opening or depositing, and `suspend_trader` isn't callable yet (#65).

## 3. Pricing

| Step | Instruction | Signer | Effect |
| --- | --- | --- | --- |
| 8 | `publish_quote` mid 4.05%, half-spread 2 bp, max 5,000,000 | operator | Quote replaced with a new `published_at` |

A quote is executable for 24 hours. Pay-fixed opens at mid + spread (4.07%), receive-fixed at mid − spread (4.03%). Refused: spread above the market's maximum, a mid of zero or above the rate ceiling, a halted market or paused program (REQ-74 says quotes should still publish then; #65).

## 4. Opening a position

There are two ways to open today. Both create a `Position` at `["position", market, trader, position_count]`, lock `initial_margin_bps × N` of the trader's margin, commit `operator_commit_bps × N` of the reserve, and add N to open interest.

**At the quote (`open_position`, origin Quote).** The trader alone signs. The program takes K from the quote, derives the period from the trade date, and checks that the quote is fresh and the notional is within both the market bounds and the quote's size.

**Operator-submitted RFQ deal (`open_position_signed`, origin Rfq).** The terms are agreed off-chain. The operator sets side, notional, fixed rate and expiry, and both the operator and the trader sign one transaction. The program checks that the co-signer is the market's operator, that the offer hasn't expired, that `now < period_start`, and that the period dates are the ones the market derives for today. No quote is needed.

Refused on both paths: halted market or paused program, notional out of bounds, not enough free margin, not enough uncommitted reserve, open interest above the cap. The `rfq-refusals` and `reserve` scenarios trigger each of these on devnet.

The operator-posted offer path (`post_offer`, `accept_offer`, `cancel_offer`) is designed but not built (#66).

**Worked example (P1).** Trade date T0. The operator and trader-1 agree pay-fixed 1,000,000 at 4.07%:

- period_start = T0 + 3 months, period_end = T0 + 6 months, each rolled to a business day: 91 days
- trader-1 locked margin 20,000, reserve committed 20,000, open interest +1,000,000

| | Trader-1 margin | Locked | Free | Reserve | Committed | Open interest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Before | 100,000 | 0 | 100,000 | 2,000,000 | 0 | 0 |
| After open | 100,000 | 20,000 | 80,000 | 2,000,000 | 20,000 | 1,000,000 |

## 5. Forward and live

The position stores one status, `Open`. It is *forward* until `period_start` and *live* after it. Nothing changes on-chain at `period_start`, except that an RFQ deal for that period can no longer be opened (`PeriodStarted`). Positions are never amended.

## 6. Leaving a position

A position leaves `Open` exactly once, by one of three routes.

### Close early (`close_position`, trader, before period_end)

The trader exits at the opposite side of a fresh quote: a pay-fixed position closes at mid − spread, a receive-fixed one at mid + spread. The program pays `N × (Q − K) × days / 360`, capped at the losing side's lock, releases both locks and marks the position Closed.

**Example (P4).** Receive-fixed 750,000 at 4.04%. Four weeks later the quote is 4.25% ± 2 bp, so the position closes at 4.27%: 750,000 × (4.27% − 4.04%) × 91/360 = 436.041666 from the trader's margin to the reserve.

Refused: a signer who isn't the position's trader (`NotTrader`), a stale quote (`QuoteStale`), at or after period_end (`UseSettle`). The early-close fee isn't charged yet (#52).

### Settle (`publish_fixing` then `settle_position`, after period_end)

1. After period_end the operator publishes the realised rate for the period: `publish_fixing(period_start, period_end, rate, source_hash)`. This creates one immutable `Fixing` per market and period.
2. Anyone calls `settle_position`. The PnL `N × (L − K) × days / 360` (sign flipped for receive-fixed, truncated) moves between the reserve vault and the trader's margin vault. It is capped at the trader's locked margin when the trader loses and at the reserve's commit when the trader wins. Both locks are released, open interest falls by N, and the position is marked Settled.

**Example at L = 4.30%:**

| Position | Side, notional, K | PnL to trader |
| --- | --- | ---: |
| P1 | pay-fixed 1,000,000 at 4.07% | +581.388888 |
| P2 | receive-fixed 2,500,000 at 4.03% | −1,706.250000 |
| P3 | pay-fixed 500,000 at 4.07% (from the quote) | +290.694444 |

| | Trader-1 margin | Locked | Free | Reserve | Committed | Open interest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| After settling P1 | 100,581.388888 | 0 | 100,581.388888 | 1,999,418.611112 | 0 | 0 |

**Caps (settle-caps scenario).** At a 14% fixing both sides of a 1,000,000 position lose or gain more than 2%. The receive-fixed trader pays exactly its 20,000 lock, and the pay-fixed trader receives exactly the reserve's 20,000 commit.

Refused: settling before a fixing exists, settling twice (`NotOpen`), publishing a fixing before period_end or above the rate ceiling.

Requirements v2 replaces the per-period fixing with daily SOFR prints compounded into an on-chain rate index; settlement will then read L from the index checkpoints (#67).

### Unwind (`unwind_position`, after period_end + grace, no fixing)

If no fixing is published within `fixing_grace_days` after period_end, anyone can unwind. Both locks are released with no PnL and the position is marked Unwound.

**Example (P5).** Trader-2 pay-fixed 1,000,000 at 4.12% opened a week after T0, so its period ends a week after P1's. At P1's period end, unwinding P5 is refused with `GraceNotElapsed`. Five days after P5's own period end it unwinds with 0 PnL. Unwinding a position whose period has a fixing is refused with `FixingExists`.

## 7. Withdrawing

| Instruction | Signer | Allowed |
| --- | --- | --- |
| `withdraw_margin` | trader | Up to free margin (balance − locked), at any time, including while halted or paused |
| `withdraw_reserve` | operator | Up to the uncommitted reserve (balance − committed) |

In the `lifecycle` scenario trader-3 withdraws 100,290.694444: its 100,000 deposit plus P3's settlement.

## Market-wide controls

| Control | Effect while active |
| --- | --- |
| `halt_market` / `resume_market` (operator) | Opens refused with `MarketHalted`. Close, settle, unwind, deposit and withdraw still work. |
| `pause_program` / `resume_program` (admin) | Opens refused on every market with `ProgramPaused`. Same exceptions as halt. |

## Invariants

These hold after every transaction. The devnet e2e re-checks them after each confirmed transaction (REQ-76–80):

- each vault's token balance equals the balance the program records for it
- reserve committed equals the sum of open positions' commits, and is at most the reserve balance
- each trader's locked margin equals the sum of their open positions' locks, and is at most their margin balance
- open interest equals the sum of open notionals

## Where each step is tested

| Lifecycle step (#14) | LiteSVM | Devnet scenario |
| --- | --- | --- |
| config, register, market, fund reserve | `test_lifecycle_e2e` | setup |
| quote, admit, deposit | `test_lifecycle_e2e` | setup, lifecycle |
| open at quote | `test_lifecycle_e2e`, `test_open_position` | lifecycle, quote-and-close |
| open operator-signed RFQ deal | `test_open_position_signed` | lifecycle, rfq-refusals |
| close early | `lifecycle_open_close_early_withdraw`, `test_close_position` | lifecycle, quote-and-close |
| rate through period_end, settle | `lifecycle_open_fast_forward_settle_withdraw`, `test_settle_position` | lifecycle, settle-caps (per-period fixing; daily prints are #67) |
| unwind a position with no rate | `lifecycle_open_no_fixing_unwind_withdraw`, `test_unwind_position` | lifecycle |
| withdraw all | all three LiteSVM lifecycle tests | lifecycle |
| invariants after every step | vault mirrors and conservation in `test_lifecycle_e2e` | every scenario |

## Running it as a demo

For a short presentation, use the `saphire` CLI described in [devnet.md](devnet.md#two-minute-demo-the-saphire-cli): `propose` (the trader signs), `cosign` (the operator co-signs, the deal is Forward), `deal`, `accrue`, `settle` (shows the transfer) and `withdraw`.

The whole lifecycle can be run by hand on devnet, one command per step (see [devnet.md](devnet.md) for keys and setup). Each command prints the transaction and its result, and `status` shows the program clock, margins, reserve and every position. Positions can be referred to by the short form `status` prints (`5uoT…g69r`) or a unique prefix (`5uoT`). The `time` steps move the program clock and only work in the devnet build. Don't reset the clock: earlier runs already published fixings for earlier periods.

```sh
cd clients/ts
pnpm devnet setup                                                     # tops up margins and the reserve
pnpm devnet quote --mid 4.05 --spread 2                               # operator publishes a quote
pnpm devnet open --trader 1 --side pay --notional 1000000 --rate 4.07 # operator-submitted RFQ deal
pnpm devnet open-quote --trader 3 --side pay --notional 500000        # trader takes the quote at 4.07%
pnpm devnet open --trader 1 --side receive --notional 750000 --rate 4.04
pnpm devnet status                                                    # note the positions and their period
pnpm devnet time --days 28                                            # four weeks later
pnpm devnet quote --mid 4.25 --spread 2                               # rates have risen
pnpm devnet close 7BKB                                                # receive-fixed closes at 4.27%, pays the reserve
pnpm devnet time --to 2031-08-15                                      # the period_end from status
pnpm devnet fixing 5uoT --rate 4.30                                   # operator publishes L for the period
pnpm devnet settle 5uoT                                               # anyone settles: pay-fixed gains
pnpm devnet settle EbM9
pnpm devnet withdraw --trader 3                                       # deposit plus settlement back to the wallet
pnpm devnet status
```

A run of exactly this on 14 Dec 2026 (period 2031-05-15 → 2031-08-15, 92 days) gave:

| Step | Result |
| --- | --- |
| close 750,000 receive-fixed at 4.04% vs 4.27% | 440.833333 to the reserve |
| settle 1,000,000 pay-fixed at 4.07% vs 4.30% | 587.777777 to the trader |
| settle 500,000 pay-fixed at 4.07% vs 4.30% | 293.888888 to the trader |
| withdraw trader-3 | 100,293.888888 |

The amounts differ slightly from the worked examples above because this period has 92 days, not 91. To show an unwind, open a position, move the clock past its period_end plus 5 days without publishing a fixing, and run `pnpm devnet unwind <position>`.

Or run everything with its checks: `pnpm devnet e2e --scenario lifecycle`. In LiteSVM: `cargo build-sbf && cargo test -p saphire lifecycle_open -- --nocapture --test-threads=1`.
