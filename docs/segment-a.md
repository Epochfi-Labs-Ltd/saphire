# Segment A — Market & Reserve

Part A of the FRA Capstone Program Implementation Guide (20 Nov 2026), in Markdown. It covers Config, operator registration, market creation, reserve funding and withdrawal, quote publishing, trader eligibility, market halt and resume, the shared date-roll helper, and fixture and integration support. Owner: Ritam.

The per-instruction flowcharts are still only in the Segment A implementation PDF. The account and instruction cards in [implementation.md](implementation.md) are the reference for layouts, seeds and errors. The requirement IDs are defined in [requirements.md](requirements.md).

**Signers (decision 1, 20 Nov 2026).** The admin (`Config.authority`) signs only `initialize_config`, `update_config`, `register_operator`, `deactivate_operator`, `pause_program` and `resume_program`. Every other Segment A instruction is signed by the operator: `create_market` by a registered, active operator, and the rest by the market's own operator (`Market.operator`). The admin can't create, halt, resume or whitelist on a market. The signer lines below already reflect this ([#39](https://github.com/Epochfi-Labs-Ltd/saphire/issues/39)).

## A1. Scope and responsibilities

| Work area | Instructions / responsibilities | Requirements |
| --- | --- | --- |
| Protocol configuration | initialize_config; update config settings; pause/resume program | REQ-02a, 02d; shared Config |
| Operator control | register_operator; deactivate_operator | REQ-02b, 02c |
| Market setup | create_market; initialize Market, Reserve, Quote PDAs | REQ-01–06 |
| Reserve inventory | fund_reserve; withdraw_reserve; keep the balance mirror and protect committed funds | REQ-07–11 |
| Quote publication | publish_quote; validate rate, spread, size, time; advance epoch | REQ-12–16 |
| Eligibility | admit_trader; suspend_trader; re-admit trader | REQ-17–19 |
| Market controls | halt_market; resume_market; keep post-halt actions available | REQ-72–74 |
| Shared support | Modified Following date helper; test fixture; end-to-end test | Shared / Segment A |

## A2. Instruction inventory

| Instruction | Purpose | Signer | Key accounts |
| --- | --- | --- | --- |
| initialize_config | Create global protocol config and fee vault | Admin | Config, fee vault, admin |
| update_config | Change protocol fee or rate ceiling | Admin | Config |
| register_operator | Authorize an operator wallet | Admin | Config, OperatorRegistration |
| deactivate_operator | Disable an operator registration without closing the account | Admin | Config, OperatorRegistration |
| create_market | Create one market and its supporting accounts | Operator (registered, active); becomes `Market.operator` | Config, OperatorRegistration, Market, Reserve, Quote, mint, vault |
| fund_reserve | Transfer USDC from operator into reserve | Market operator | Market, Reserve, operator token account, reserve vault, token program |
| withdraw_reserve | Withdraw only uncommitted reserve USDC | Market operator | Market, Reserve, reserve vault, operator token account, token program |
| publish_quote | Replace current quote with a fresh quote | Market operator | Config, Market, Quote |
| admit_trader | Create or reactivate eligibility | Market operator | Market, Eligibility |
| suspend_trader | Set eligibility inactive, keep funds and positions | Market operator | Market, Eligibility |
| halt_market | Set market Halted | Market operator | Market |
| resume_market | Set market Active | Market operator | Market |
| pause_program | Set global `Config.paused = true` | Admin | Config |
| resume_program | Set global `Config.paused = false` | Admin | Config |
| modified_following | Roll a date per convention and calendar; a helper, not an instruction | Shared A/B | Date inputs, calendar |

## A3. Overall workflow

Admin initializes Config and fee vault → admin registers an operator → the operator creates its market → program initializes Market, Reserve vault and Quote → operator funds the reserve with settlement USDC → operator publishes a fresh quote (mid, spread, cap) → operator admits a trader → trader deposits margin (B) → Segment A infrastructure is ready for B and C → B opens an FRA using Market, Quote and Reserve → C publishes daily rates and settles or unwinds.

Reserve commitment and open-interest changes during opening, closing and settlement are owned by B and C, not by the reserve funding instructions.

## A4. Account and token relationships

Config PDA is the authority for the fee vault; Reserve PDA is the authority for the reserve vault. The Market stores the approved settlement mint and the operator. Token accounts are constrained to that mint and the expected authority.

| Account / token account | Owner / authority | Mint | Notes |
| --- | --- | --- | --- |
| Config PDA | Program-owned state | — | Protocol authority stored inside Config |
| Fee vault | Config PDA | Settlement mint | Receives open fees; destination controlled by the program |
| Market PDA | Program | — | Parent market configuration; stores `operator` |
| Reserve PDA | Program | — | Tracks balance and committed inventory |
| Reserve vault | Reserve PDA | Market settlement mint | USDC custody; balance mirror must match the token amount |
| Quote PDA | Program | — | One current quote per market |
| Eligibility PDA | Program | — | One record per market and trader |
| Operator token account | Operator wallet | Market settlement mint | Source for reserve deposits, destination for withdrawals |

## A5. Account initialization examples

| Account | Example initialized state |
| --- | --- |
| Config | authority = Admin; protocol_fee_bps = 1; fee_vault = FeeVault; rate_ceiling = 250000 (25%); paused = false |
| OperatorRegistration | operator = O; active = true |
| Market | SOFR/USDC/3×6; operator = O; margin = 200 bps; commit = 200 bps; min = 10,000 USDC; max = 5,000,000 USDC; OI cap = 50,000,000; OI = 0; status = Active; position_count = 0; index_start_date set (D2) |
| Reserve | vault = ReserveVault; balance = 0; committed = 0 |
| Quote | fixed_mid = 0; spread = 0; max_notional = 0; published_at = 0; epoch = 0 (unpublished) |
| Eligibility | market = M; trader = T; active = true |

## A6. Instruction-by-instruction details

### A6.1 initialize_config
**Signer:** admin, who becomes `Config.authority`.
**Accounts:** admin; Config PDA; fee vault token account; settlement mint; token program; system program.
**Logic:** 1) Validate config values. 2) Initialize Config PDA. 3) Create the fee vault with Config as authority and the settlement mint. 4) Store authority, fee, rate ceiling, vault, `paused = false`, bump. 5) Emit event.
**Example:** `Config.authority = Admin`; `protocol_fee_bps = 1`; `rate_ceiling = 250000`; `paused = false`; `fee_vault` points to a zero-balance vault.

### A6.2 register_operator
**Signer:** admin.
**Accounts:** admin; Config; OperatorRegistration PDA; operator wallet (not a signer); system program.
**Logic:** 1) Verify signer = `Config.authority`. 2) Derive the registration PDA. 3) Initialize the account. 4) Store operator and `active = true`.
**Example:** O is registered; `OperatorRegistration(O).active = true`. O can now create a market.

### A6.3 deactivate_operator
**Signer:** admin.
**Accounts:** admin; Config; OperatorRegistration PDA.
**Logic:** 1) Verify signer = `Config.authority`. 2) Validate the registration address and stored operator. 3) Set `active = false`. 4) Keep the account.
**Example:** O.active true → false. Existing market state and reserve stay intact (REQ-02c), and O can't create another market. Effect on O's other operator actions: see A15.

### A6.4 create_market
**Signer:** a registered, active operator. The signer becomes `Market.operator`. The admin doesn't sign.
**Accounts:** operator (signer, payer); Config; OperatorRegistration PDA for the signer; settlement mint; Market PDA; Reserve PDA; reserve vault; Quote PDA; token and system programs.
**Logic:** 1) Verify the signer's OperatorRegistration exists and is active. 2) Validate benchmark, mint, conventions and parameter ranges. 3) Validate margin and commit nonzero; min ≤ max. 4) Derive Market and reject a duplicate. 5) Initialize Market with `operator = signer`, counters at zero, `index_start_date`, rate index at 1.0. 6) Initialize Reserve and vault (`balance = committed = 0`). 7) Initialize Quote as unpublished.
**Example:** Market M created Active with O as operator; OI = 0, position_count = 0; Reserve balance = 0, committed = 0; Quote epoch = 0.

### A6.5 fund_reserve
**Signer:** the market's operator.
**Accounts:** operator; Market; Reserve PDA; operator source token account; reserve vault; settlement mint; token program.
**Logic:** 1) Verify signer = `Market.operator`. 2) Validate Market/Reserve/vault linkage and mint. 3) Reject amount = 0. 4) Validate source owner and balance. 5) Transfer operator → reserve vault via CPI. 6) Increment `Reserve.balance`. 7) Assert the mirror matches the vault.
**Example:** before: operator token 1,000,000; reserve 0; committed 0. Deposit 600,000. After: operator 400,000; reserve vault 600,000; `Reserve.balance = 600,000`; committed 0.

### A6.6 withdraw_reserve
**Signer:** the market's operator.
**Accounts:** operator; Market; Reserve PDA; reserve vault; operator destination token account; token program.
**Logic:** 1) Verify signer = `Market.operator`. 2) Validate accounts, mint and authority. 3) Reject amount = 0. 4) `withdrawable = balance − committed`, checked. 5) Reject if amount > withdrawable. 6) Reserve PDA signs the token transfer. 7) Decrement balance.
**Example:** balance 600,000; committed 550,000; withdrawable 50,000. Withdraw 100,000 → rejected, unchanged. Withdraw 40,000 → balance 560,000; committed 550,000; withdrawable 10,000.

### A6.7 publish_quote
**Signer:** the market's operator.
**Accounts:** operator; Config; Market; Quote PDA; Clock sysvar.
**Logic:** 1) Verify signer = `Market.operator`. 2) Validate market and quote linkage. 3) Refuse only if the market is Closed; publishing is allowed while Halted (X4) and while the program is Paused (X5). 4) Validate mid > 0 and ≤ rate ceiling. 5) Validate spread ≤ market maximum. 6) Validate quote max notional within the market bounds. 7) `published_at = now`. 8) `epoch = epoch + 1`; the operator never passes an epoch (REQ-14). 9) Write quote fields.
**Example:** mid = 40500 (4.0500%); spread = 2 bps; max = 2,000,000 USDC; published_at = now; epoch = 1. Pay-fixed 4.0700%; receive-fixed 4.0300% (B derives).

### A6.8 admit_trader
**Signer:** the market's operator.
**Accounts:** operator (signer, payer); Market; Eligibility PDA; trader wallet (not a signer); system program.
**Logic:** 1) Verify signer = `Market.operator` and its registration is active. 2) Derive the eligibility PDA. 3) Initialize if absent, or reactivate if it exists. 4) Store market, trader and `active = true`.
**Example:** T previously inactive or absent; `Eligibility(M, T).active = true`. T may now deposit and open, subject to B's rules. The operator's KYC and eligibility checks happen off-chain before this call.

### A6.9 suspend_trader
**Signer:** the market's operator.
**Accounts:** operator; Market; Eligibility PDA.
**Logic:** 1) Verify signer = `Market.operator` and its registration is active. 2) Validate the eligibility belongs to M and T. 3) Set `active = false`. 4) Don't close the account or touch margin or positions.
**Example:** T had 20,000 margin and one Open position. After suspension: not eligible; margin still 20,000; position still Open. Opening is blocked; withdrawing free margin is still allowed (REQ-26).

### A6.10 halt_market
**Signer:** the market's operator. The admin's tool for every market at once is `pause_program`.
**Accounts:** operator; Market.
**Logic:** 1) Verify signer = `Market.operator` and its registration is active. 2) Require `status == Active`. 3) Set `status = Halted`. B checks status before every open; everything else continues (REQ-74).
**Example:** Active → Halted. Opens are refused; settle, unwind, early close, margin and reserve deposits and withdrawals, quotes and daily rates still work.

### A6.11 resume_market
**Signer:** the market's operator.
**Accounts:** operator; Market.
**Logic:** 1) Verify signer = `Market.operator` and its registration is active. 2) Require `status == Halted` (not Closed). 3) Set `status = Active`.
**Example:** Halted → Active; opens allowed again if every other check passes.

### A6.12 pause_program
**Signer:** admin.
**Accounts:** admin; Config.
**Logic:** 1) Verify signer = `Config.authority`. 2) Set `paused = true`. Pause blocks opens (IX-18, IX-19, accept_offer) only (X5).
**Example:** `Config.paused` false → true. New opens are blocked on every market; withdrawals and settlement continue.

### A6.13 resume_program
**Signer:** admin.
**Accounts:** admin; Config.
**Logic:** 1) Verify signer = `Config.authority`. 2) Set `paused = false`.
**Example:** `Config.paused` true → false. Opens may resume, subject to market status.

## A7. Reserve state examples: balances and commitments

| Scenario | Reserve.balance | Reserve.committed | Withdrawable | Expected |
| --- | --- | --- | --- | --- |
| Fresh market | 0 | 0 | 0 | No inventory available |
| Operator deposits 600,000 | 600,000 | 0 | 600,000 | Funding succeeds |
| Position opened: commit 20,000 | 600,000 | 20,000 | 580,000 | B updates committed |
| Operator withdraws 100,000 | 500,000 | 20,000 | 480,000 | Withdrawal allowed |
| Attempt to withdraw 490,000 | 500,000 | 20,000 | 480,000 | Rejected; no state change |
| Settlement pays out and releases commit | Updated by C | 0 for that position | Depends on final balance | C owns settlement accounting |

`Reserve.balance` mirrors the token balance; `Reserve.committed` is an accounting lock, not a separate token deposit. B updates commitments when opening and closing; C when settling and unwinding.

## A8. Quote examples and rate units

| Input | Value | Stored representation |
| --- | --- | --- |
| Fixed mid | 4.0500% | `fixed_mid = 40500` (percent scaled by 10⁴) |
| Half-spread | 2 bps | `half_spread_bps = 2` |
| Pay-fixed quote | 4.0700% | mid plus 2 bp; B computes |
| Receive-fixed quote | 4.0300% | mid minus 2 bp; B computes |
| Rate ceiling | 25.0000% | `rate_ceiling = 250000` |
| Quote max notional | 2,000,000 USDC | 6-decimal base units in u64 |

One basis point = 0.01 percentage point. With rates scaled 10⁴ per percentage point, 1 bp = 100 rate units (`fra_math::RATE_UNITS_PER_BP`).

## A9. Modified Following date-roll helper (shared)

If the target date is a business day, keep it. If not, move forward to the next business day unless that crosses into the next month; if it does, move back to the preceding business day. The real US government securities calendar has holidays, so the weekend-only implementation (`fra_math::WeekendOnly`) is labelled as a simplification.

| Case | Expected result |
| --- | --- |
| Target is a business day | No change |
| Saturday/Sunday; following business day stays in month | Roll forward |
| Non-business day; forward roll crosses month | Roll back to prior business day within the month |
| US holiday | Not handled in v1 (weekends only); SIFMA calendar on the roadmap |
| Period dates | Segment B derives trade date + 3 months and + tenor with this helper |

Calendars are passed in through the `Calendar` trait, so a SIFMA calendar can replace `WeekendOnly` without changing callers. A owns the helper interface; B owns period-date derivation.

## A10. Validation and negative-test matrix

| Instruction | Reject cases (minimum) |
| --- | --- |
| initialize_config | invalid fee or rate ceiling; duplicate Config |
| update_config | signer ≠ `Config.authority`; invalid fee or rate ceiling |
| register_operator | signer ≠ `Config.authority`; duplicate registration |
| deactivate_operator | signer ≠ `Config.authority`; wrong registration PDA or operator mismatch; already inactive |
| create_market | unregistered or inactive operator; duplicate market; margin = 0; commit = 0; min > max; unsupported mint, benchmark or convention; invalid limits |
| fund_reserve | signer ≠ `Market.operator`; inactive operator; zero amount; wrong mint; wrong token owner; insufficient source funds; mismatched Market/Reserve/vault |
| withdraw_reserve | signer ≠ `Market.operator`; zero; amount > balance − committed; wrong mint or authority; vault/state mismatch |
| publish_quote | signer ≠ `Market.operator`; inactive operator; mid = 0; mid > ceiling; spread > max; invalid size; closed market |
| admit_trader | signer ≠ `Market.operator`; inactive operator; invalid market; bad eligibility PDA |
| suspend_trader | signer ≠ `Market.operator`; inactive operator; wrong market or trader PDA; already suspended |
| halt_market | signer ≠ `Market.operator`; inactive operator; market not Active |
| resume_market | signer ≠ `Market.operator`; inactive operator; market not Halted |
| pause_program / resume_program | signer ≠ `Config.authority`; wrong Config PDA |

## A11. Events

| Event | Fields |
| --- | --- |
| ConfigInitialized | authority, fee bps, rate ceiling, fee vault |
| OperatorRegistered / OperatorDeactivated | operator, admin |
| MarketCreated | market, operator, keeper, mint, benchmark, offset, tenor |
| ReserveFunded / ReserveWithdrawn | market, operator, amount, new balance, committed |
| QuotePublished | market, mid, spread, size cap, timestamp, epoch |
| TraderAdmitted / TraderSuspended | market, trader, operator |
| MarketHalted / MarketResumed | market, operator |
| ProgramPaused / ProgramResumed | authority |

## A12. Shared ownership boundaries

| Field / account | Segment A | Segment B | Segment C |
| --- | --- | --- | --- |
| Config | Initialize; manage fee config and global pause | Read fee and pause; fee transfer at open | Read rate ceiling |
| Market | Create, configure, status, parameters | Read parameters; ± OI; `position_count` at open | Read; − OI on settle/unwind; rate index on daily print |
| Reserve | Initialize; fund/withdraw; protect committed on withdraw | ± committed on open/early close | Update committed and balance on settle/unwind |
| Quote | Publish and overwrite | Read for open rates and early-close quote | Not read |
| Eligibility | Admit/suspend | Check active before deposit, open, accept | Settlement never depends on it |
| Position | Not the owner | Create; early close → Closed | Settle → Settled; unwind → Unwound |

Never reset a whole shared account after initialization. Change only the fields the instruction owns. Keep counters, commitments, vault addresses and bumps.

## A13. Test fixture and end-to-end workflow

The fixture is in Rust on LiteSVM, not TypeScript (D3). Its API and the lifecycle steps are in [testing.md](testing.md).

End-to-end acceptance checklist: Config initialized and fee vault validated; operator registration active; market created by that operator with the correct parameters; reserve funded and token mirror verified; quote published and fresh; trader admitted and margin deposited (B); position opened with locks, commit and OI (B); daily rates published through `period_end` (C); settlement completed (C); locks and commitments released, OI reduced; final balances and all invariants checked.

## A14. Recommended work order

| Order | Build | Exit criterion |
| --- | --- | --- |
| 1 | Freeze shared structs, seeds, units, error enum, account ownership | B and C confirm the interface |
| 2 | Config + fee vault | Initialize, validate, tests |
| 3 | Operator registration / deactivation | Authorization and active-state tests pass |
| 4 | Market + Reserve + Quote PDA initialization | Valid and invalid creation tests pass |
| 5 | Fund / withdraw reserve | CPI works; balance mirror; committed protected |
| 6 | Quote publication | Rate, spread, epoch, size validation and tests |
| 7 | Eligibility admission / suspension | Market operator only; other state untouched |
| 8 | Halt / resume and global pause | Opens blocked, everything else still available |
| 9 | Date-roll helper interface | Calendar policy agreed and tests pass |
| 10 | Reusable fixture | B can run open-position tests on it |
| 11 | E2E integration + regression | Full lifecycle and accounting invariants pass |

## A15. Decisions

| Question | Outcome |
| --- | --- |
| Who creates a market | The registered operator, signing for itself (decision 1). The admin doesn't create markets. |
| Who admits, suspends, halts, resumes | The market's operator (decision 1). |
| Quote epoch | Program-advanced (X3, REQ-14). |
| Quote update while halted | Allowed (X4). |
| Global pause scope | Blocks opens only (X5). |
| Settlement mint | `anchor_spl::token_interface`, so SPL Token and Token-2022 both work (D4). |
| Fee vault | Config PDA is the authority. |
| Date rolling | Program computes Modified Following with a weekend-only calendar in v1; SIFMA calendar on the roadmap. |
| Index anchor | `index_start_date` set at create_market (D2). |
| Re-admission | `admit_trader` reactivates an existing Eligibility. |
| Quote freshness | Publisher stores `published_at`; B checks freshness at open and early close. |
| Operator deactivation | **Open.** REQ-02c requires only that new market creation is refused. The program currently requires an active registration for every operator instruction, so a deactivated operator also can't withdraw its free reserve. Decide whether reserve withdrawal stays possible. |

## A16. Segment A deliverables

| Deliverable | What it means |
| --- | --- |
| Config account + instructions | Global authority, fee and rate config, pause state |
| OperatorRegistration account + instructions | Register and revoke operators |
| Market account + create_market | Market parameters, counters, status |
| Reserve account + vault | Liquidity custody and accounting |
| fund_reserve / withdraw_reserve | Operator inventory operations that never touch committed funds |
| Quote account + publish_quote | Fresh daily quote for pricing |
| Eligibility account + admit/suspend | Operator-managed whitelist per market |
| halt/resume controls | Per-market safety control for the operator |
| Modified Following helper | Shared date convention interface |
| Reusable fixture | B can create test markets quickly |
| E2E test | Full FRA lifecycle across A, B and C |
