# Saphire — on-chain Forward Rate Agreements on Solana

Turbin3 Q4 2026 Builders Cohort capstone · Category: Real World Assets

Saphire lets an eligible trader enter a **forward rate agreement (FRA) on a real-world interest rate** against a single operator who quotes from its own inventory, and settles the one resulting cashflow in USDC when the rate is known. It is a *prop AMM* in the market-making sense: operator inventory, fixing-anchored, program-computed quote — no pooled LPs, no curve on-chain.

**v1 market:** USD · SOFR compounded in arrears · 3×6 · ACT/360 · Modified Following · settled undiscounted at maturity.

```
settlement = N × (L − K) × τ        τ = actual days / 360
```
capped at the losing side's locked amount. Pay-fixed gains when the fixing L ends above the agreed rate K; receive-fixed gains when it ends below.

## Devnet deployment

| | |
| --- | --- |
| **Devnet program ID** | [`2yiQybNFwRifs7H8U6Xz1j6vLybpH6UTbSFLtgCBJt81`](https://explorer.solana.com/address/2yiQybNFwRifs7H8U6Xz1j6vLybpH6UTbSFLtgCBJt81?cluster=devnet) |
| Build | `cargo build-sbf --features devnet` (adds an admin-only clock offset so demos can reach period end; see [docs/devnet.md](docs/devnet.md)) |
| Settlement mint | test USDC [`CWAvSkT5rw4tHEKC8wkwLgJDsXkpDvZQ5viHMg4wANKB`](https://explorer.solana.com/address/CWAvSkT5rw4tHEKC8wkwLgJDsXkpDvZQ5viHMg4wANKB?cluster=devnet) |
| Market | SOFR / test USDC 3×6 (start +3 months, 3-month tenor), [`53e6SPaV…7Bnc`](https://explorer.solana.com/address/53e6SPaViWX4tbZk9XmeugYdVnXvD1zbH2q4EkSV7Bnc?cluster=devnet) |
| IDL and client | [`idl/saphire-devnet.json`](idl/saphire-devnet.json), Codama client in [`clients/ts`](clients/ts) |
| Latest run | [docs/devnet-report.md](docs/devnet-report.md): every account, transaction and check, with Explorer links |
| Demo CLI | `saphire`: the trader signs, the operator co-signs, accrue, settle, withdraw ([docs/devnet.md](docs/devnet.md#two-minute-demo-the-saphire-cli)) |

The localnet/default build keeps the program ID `F9VadtDtoBZcTn3DACUYAFQMrUYFe6BJp462ssLW1VaV` (see [docs/toolchain.md](docs/toolchain.md)).

## Tests

**On devnet.** `pnpm devnet e2e` runs seven scenarios against the deployed program: the full lifecycle with several traders, both quote sides with early closes, every RFQ refusal, operator reserve management, halt and pause, settlement caps, and admin flows. Each transaction is checked against hand-computed amounts or the expected error code, and the margin, reserve and open-interest invariants (REQ-76–80) are re-checked after every confirmed transaction. The run writes [docs/devnet-report.md](docs/devnet-report.md).

![Devnet e2e passing](docs/images/devnet-e2e.png)

**In LiteSVM.** 194 program tests (one file per instruction plus three lifecycle end-to-end tests that fast-forward the clock) and 43 `fra_math` tests, run in CI on every PR.

![cargo test passing](docs/images/cargo-test.png)

```sh
cargo build-sbf && cargo test --workspace --locked             # LiteSVM, see docs/testing.md
cd clients/ts && pnpm install && pnpm devnet e2e               # devnet, needs the keys in docs/devnet.md
```

## Implementation status

The design below is the full v1. This is what the deployed program does today:

| Area | Status |
| --- | --- |
| Config, operator allowlist, pause/resume | built, tested on devnet |
| Market, reserve fund/withdraw, quote, halt/resume | built, tested on devnet |
| Margin, open at quote, RFQ co-signed open, early close | built, tested on devnet |
| Fixing, settlement with caps, unwind after grace | built, tested on devnet (per-period `publish_fixing`) |
| Trader suspension, eligibility checks on open/deposit, quote epoch, quotes while halted (REQ-74) | backlog [#65](https://github.com/Epochfi-Labs-Ltd/saphire/issues/65) |
| Operator offers (`post_offer`, `accept_offer`, `cancel_offer`) | backlog [#66](https://github.com/Epochfi-Labs-Ltd/saphire/issues/66) |
| Daily SOFR prints and on-chain rate index | backlog [#67](https://github.com/Epochfi-Labs-Ltd/saphire/issues/67) (`fra_math::index` is built) |
| Protocol fee on open, early-close fee | backlog [#52](https://github.com/Epochfi-Labs-Ltd/saphire/issues/52) |

## Roles

| Role | Does | Does not |
| --- | --- | --- |
| **Admin** (`Config.authority`) | initialize/update config (fees, rate ceiling), register operators, pause/resume the program | create markets, admit traders, touch margin or positions |
| **Operator** | create and control its market: fund/withdraw reserve, publish the daily quote, admit/suspend traders, halt/resume, publish the fixing, sign RFQ deals | change fees, settle, alter a position |
| **Trader** | deposit/withdraw USDC margin, open at quote, open an RFQ deal co-signed by the operator, accept an operator's offer, close early | anything on the market or reserve |
| **Anyone** (crank) | `settle_position`, `unwind_position` | anything else |

## Instructions by segment

Three segments, three owners, dependencies A → B → C.

![Instruction map](docs/diagrams/instructions.svg)

| Segment | Owner | Instructions |
| --- | --- | --- |
| **A — Market & Reserve** | Ritam | `initialize_config`, `update_config`, `register_operator`, `deactivate_operator` (admin) · `create_market`, `fund_reserve`, `withdraw_reserve`, `publish_quote`, `admit_trader`, `suspend_trader`, `halt_market`, `resume_market` (operator) · `pause_program`, `resume_program` (admin) |
| **B — Positions** | Liam | `init_trader_margin`, `deposit_margin`, `withdraw_margin`, `open_position`, `open_position_signed`, `accept_offer`, `close_position` (trader) · `post_offer`, `cancel_offer` (operator) · shared `fra_math` crate |
| **C — Fixing & Settlement** | Greg | `publish_fixing` (operator) · `settle_position`, `unwind_position` (anyone) · keeper cron · fuzz suite for the cross-cutting rules |

## Accounts

One owning segment per account defines the layout; the ownership table in the implementation guide says which fields other segments may write.

![Account map](docs/diagrams/accounts.svg)

| Account | Seeds | Purpose |
| --- | --- | --- |
| `Config` | `["config"]` | authority, protocol fee bps, fee vault, rate ceiling, paused |
| `OperatorRegistration` | `["operator", operator]` | admin allowlist of operators |
| `Market` | `["market", benchmark_id, mint, start_offset, tenor]` | conventions, risk parameters, status, open interest, position counter |
| `Reserve` (+ vault) | `["reserve", market]` | operator inventory: balance, committed |
| `Quote` | `["quote", market]` | fixed mid, half-spread, size cap, published_at, epoch |
| `Eligibility` | `["eligible", market, trader]` | per-market whitelist |
| `TraderMargin` (+ vault) | `["margin", market, trader]` | balance, locked; free = balance − locked |
| `Position` | `["position", market, trader, position_count]` | the FRA: side, N, K, period dates, locks, status |
| `Offer` | `["offer", market, trader, offer_id]` | operator-posted deal waiting for the trader to accept |
| `Fixing` | `["fixing", market, period_start, period_end]` | realised rate for a period, immutable |

Units: amounts are USDC base units (u64); rates are u64 scaled 10⁴ per percent (4.0700% = 40700, 1 bp = 100); bps are u16; dates are Unix seconds; locks/commits/fees round up, PnL truncates toward zero — all in `fra_math`.

## fra_math

`crates/fra_math` is the one place pricing, dates, the rate index and rounding are computed. It is used by the program and is shared with offchain code. It has no Solana dependencies and no floats, and it uses a 256-bit intermediate for index maths. Use it like `constant_product_curve::ConstantProduct`, either through its types or through the free functions underneath them:

```rust
use fra_math::{Fra, Quote, RateIndex, Side, WeekendOnly};

let quote = Quote { fixed_mid: 40_200, half_spread_bps: 5 };
let fra = Fra::at_quote(quote, Side::PayFixed, notional, now, offset_months, tenor_months, &WeekendOnly)?;
let amounts = fra.open_amounts(params)?;               // lock, commit, fee (rounded up)

let mut index = RateIndex::init();                     // 1.0 = 10^18
index.accrue(daily_rate, days_applied)?;               // one daily print
let realised = index.rate_since(start_index, fra.days)?;
let payout = fra.settlement(realised, locked_margin, committed_reserve)?; // capped, truncated
```

Run `cargo test -p fra_math` for its unit tests, the worked examples from the cards and the property tests. One thing to know: the window rate from the daily index includes compounding. A flat 4.30% over 89 days reads back as 4.3224%, so settling through the index pays 623,988,888 base units, not the 568,611,111 a simple rate would give.

Calendars are passed in, not owned by the crate. `WeekendOnly` is the default; any type implementing `Calendar` (for example one with a government's holidays) can replace it. Date rolls search forward or back until they find a business day, so a calendar must always have one within an agreement's period. The crate does not check this: callers (the frontend, the keeper) must validate a calendar before using it.

## Order lifecycle

There are three ways to open. A trader-initiated RFQ is negotiated off-chain and submitted in one transaction co-signed by the operator. An operator-initiated deal is posted on-chain as an Offer, and the trader accepts it in a second transaction. A program-priced open at the quote needs no RFQ. Once Open a deal is live and unamendable. Forward and Live are phases of one stored status, split by the clock at `period_start`. [docs/lifecycle.md](docs/lifecycle.md) walks through it step by step with worked numbers.

![Order state machine](docs/diagrams/state-machine.svg)

| State | Where | Leaves by |
| --- | --- | --- |
| REQUESTED → QUOTED → AGREED | off-chain | trader submits the operator-co-signed open before `period_start` → OPEN · FORWARD |
| OPEN | on-chain (`Offer`) | trader accepts before `expires_at` and `period_start` → OPEN · FORWARD; operator cancels → gone |
| OPEN · FORWARD | on-chain | clock reaches `period_start`; or trader closes early → CLOSED |
| OPEN · LIVE | on-chain | fixing published and anyone settles → SETTLED; early close → CLOSED; no fixing after grace → UNWOUND |
| SETTLED / CLOSED / UNWOUND | terminal | — |

## Where the segments overlap

Every shared thing needs an agreed interface before either side codes it; the shared state contract is frozen and tagged before any instruction is written.

![Segment overlaps](docs/diagrams/overlaps.svg)

## What is on-chain and what is not

| On-chain | Off-chain |
| --- | --- |
| the accounts above; executable quote (mid ± spread, size, freshness); deal verification; locks, commitments, fees, settlement arithmetic and caps; the fixing record | RFQ negotiation; the operator's pricing engine and hedging book (closed); SOFR compounding script (inputs hashed into `Fixing.source_hash`); keeper cron; indexer |

## Signed deals (decision D1)

RFQ deals use a **co-signer**. The operator signs the trader's `open_position_signed` transaction, and the runtime verifies both signatures. There is no Ed25519 parsing and no `UsedNonce` account. Replay protection and expiry come from the transaction's recent blockhash plus `expires_at` and `now < period_start`. Operator-initiated deals use a **two-step flow**: `post_offer` creates an `Offer`, the trader calls `accept_offer`, and the operator can call `cancel_offer`. A durable nonce can be added later if needed. See [#2](https://github.com/Epochfi-Labs-Ltd/saphire/issues/2).

## Documents

- [Requirements v2](docs/requirements.md): use cases and REQ-01–86 with Given/When/Then tests.
- [Implementation guide](docs/implementation.md): account cards, instruction cards, signers, errors.
- [Lifecycle](docs/lifecycle.md): one FRA from setup to withdrawal, step by step, with signers, checks, worked numbers and where each step is tested.
- [Segment A](docs/segment-a.md): Market & Reserve detail, signers, validation matrix, decisions.
- [Testing](docs/testing.md): running the tests, the fixture API and the lifecycle steps.
- [Toolchain](docs/toolchain.md): pinned versions, setup and the CI checks.
- [Devnet](docs/devnet.md): devnet build, keys, deploy and the demo scripts. Latest run: [devnet report](docs/devnet-report.md).
- [Skeleton](docs/skeleton.md): what each file in the repo is, and what is still planned.
- Program Implementation Guide (Segments A, B, C), PDF: the source of the pages above; Parts B and C and the flow diagrams are still only in the PDF.
- Section 2: Process Log — first drafts, self-check, red-team decisions.
- Meeting notes and decision matrix (14 decisions).

Markdown copies of these will live under `docs/` as they are finalised.

## Repository layout

File by file in [docs/skeleton.md](docs/skeleton.md).

```
programs/saphire/        Anchor program (segments A, B, C as modules)
crates/fra_math/         shared pricing, date and rounding helpers
programs/saphire/tests/  Rust LiteSVM tests and fixtures (see docs/testing.md)
clients/ts/              Codama TypeScript client and devnet demo scripts (see docs/devnet.md)
keeper/                  settle/unwind cron and SOFR fixing script (planned)
docs/                    this README's diagrams and the markdown docs
```

## License

MIT — see [LICENSE](LICENSE). The on-chain program, SDK, keeper and tests are open source; an operator's pricing engine is its own.
