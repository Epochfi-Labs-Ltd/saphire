# Requirements (v2)

Part 0 of the FRA Capstone Program Implementation Guide (20 Nov 2026), in Markdown. The instruction and account cards that implement these requirements are in [implementation.md](implementation.md).

## Changes since the submitted requirements

| Change | Source |
| --- | --- |
| An admin role controls the program config only: fees, rate ceiling, global pause, operator allowlist. A registered operator creates and controls its own market. | decision 1 |
| The on-chain RFQ instructions (REQ-42–50) collapse into `open_position_signed`, co-signed by the operator, plus a two-step offer flow (`post_offer`, `accept_offer`, `cancel_offer`). No Ed25519 parsing, no nonce account. | D1, [#2](https://github.com/Epochfi-Labs-Ltd/saphire/issues/2) |
| REQ-14: the program advances the quote epoch. The operator no longer supplies it. | X3, [#41](https://github.com/Epochfi-Labs-Ltd/saphire/issues/41) |
| REQ-51–55: the one-off fixing per period is replaced by daily rate prints compounded into a rate index on the market. The realised rate `L` is read from the index at `period_start` and `period_end`. | X1, D2, [#41](https://github.com/Epochfi-Labs-Ltd/saphire/issues/41) |
| REQ-74: quote publication and daily prints continue while a market is halted or the program is paused. Halt and pause block opens only. | X4, X5 |

The accounts draft that closed the original requirements doc is superseded by the account cards in [implementation.md](implementation.md).

**Status of the code.** The program on `main` still has the per-period `publish_fixing` instruction and the `Fixing` account. `fra_math` has the rate index, and `Market` has `index_start_date`. The instructions for daily prints and rate checkpoints aren't built yet.

---

## R1. Summary

The program lets an eligible trader enter a forward rate agreement (FRA) on a real-world interest rate against a single operator who quotes from its own inventory. It settles the one resulting cashflow in USDC when the rate is known. One market is in scope: USD, SOFR, 3×6, settled at maturity. Pricing is computed by the program from the operator's published daily quote. An RFQ path exists for tickets above the auto-quote cap.

**In scope**
- The admin initialises the program config (fees, rate ceiling, pause) and registers operators.
- A registered operator creates a market and funds its reserve (single depositor, no share token).
- The operator publishes a daily quote: fixed mid, spread, size limits.
- The operator whitelists a trader. The trader posts USDC margin and opens an FRA at the program-computed rate or via RFQ.
- The operator publishes the SOFR print every business day. The program compounds the prints into the market's rate index. Anyone settles once the index covers a position's period.
- A trader may close early at the current quote, paying a fee.
- Positions that can't be settled because the prints stop are unwound without PnL.
- One jurisdiction, one eligibility list per market.

**Out of scope**
- Bidirectional RFQ and yield-bearing collateral.
- Tokenised positions and any secondary market.
- On-chain curve construction: the operator computes its mid off-chain.
- Other instruments (IRS, basis, cross-currency) and other currencies.
- Pooled third-party liquidity or LP tokens.
- Amendments: a deal is live and can't be changed once Open.

## R2. The USD market: conventions chosen

The simplest FRA that is still a real one: SOFR compounded in arrears over the period, settled undiscounted at maturity. This avoids Term SOFR licensing, needs no discount factor on-chain, and matches how SOFR itself is published, one print per business day.

| Convention | Value | Why |
| --- | --- | --- |
| Currency / settlement mint | USD / USDC | Deepest stablecoin, deepest hedgers |
| Benchmark | SOFR, compounded daily in arrears over the period | Official NY Fed rate; no licence |
| Rate source | Daily SOFR prints, compounded on-chain into a rate index | One print per business day, as the NY Fed publishes it |
| Structure | 3×6 | Standard 3-month FRA starting 3 months after trade |
| Day count | ACT/360 | USD money-market convention |
| Business-day convention | Modified Following | Period dates roll forward unless that crosses month-end |
| Calendar | US government securities (SIFMA); weekends only in v1 | SOFR publication calendar |
| Rate known | Period end (in arrears) | The compounded rate is only known then |
| Settlement date | Period end, once the index covers the period | One transfer, no discounting |
| Settlement amount | N × (L − K) × τ, to the payer-fixed if positive, else to the receiver-fixed | τ = days in period / 360 |
| Rate precision | 1/100 bp (4 decimals of a percent) | Stored as integer basis points × 100 |
| Notional precision | USDC base units (6 decimals) | |

Settlement at maturity means both sides' collateral is locked for the full 6 months. Settlement at the start of the period with discounting (the TradFi convention) is listed under open decisions.

## R3. FRA fields

**Set once per market**

| Field | Example | Meaning |
| --- | --- | --- |
| benchmark | SOFR | Floating index the daily prints come from |
| settlement_mint | USDC | Currency of margin and settlement |
| start_offset_months / tenor_months | 3 / 3 | Months to period start; length of the period |
| day_count_basis | 360 | Denominator of τ |
| business_day_convention | Modified Following | Date roll rule |
| initial_margin_bps | 200 | Trader margin as bps of notional |
| operator_commit_bps | 200 | Operator inventory committed per position |
| min_notional, max_notional | 10,000 / 5,000,000 USDC | Auto-quote bounds; above max → RFQ |
| open_interest_cap | 50,000,000 USDC | Total notional the market may carry |
| quote_validity_secs | 86,400 | How old a quote may be and still trade |
| index_start_date | 2026-11-19 | Business day the rate index starts from (D2) |
| fixing_grace_days | 5 | Days after period end before unwind is allowed |
| early_close_fee_bps | 5 | Fee on notional for closing before maturity |
| protocol_fee_bps | 1 | Fee on notional at open, to the protocol |
| status | Active / Halted / Closed | |

**Published by the operator, daily or more (the quote)**

| Field | Example | Meaning |
| --- | --- | --- |
| fixed_mid | 4.0500% | Operator's fair forward rate for the period |
| half_spread_bps | 2 | Pay-fixed at mid + 2 bp; receive-fixed at mid − 2 bp |
| max_notional_at_quote | 2,000,000 USDC | May be lower than the market max |
| published_at | slot time | Freshness |
| epoch | 1042 | Set by the program: number of quotes published so far |

**Fixed at trade, per position**

| Field | Example | Meaning |
| --- | --- | --- |
| trader | pubkey | Counterparty to the operator |
| side | PayFixed / ReceiveFixed | From the trader's view |
| notional N | 1,000,000 USDC | |
| fixed_rate K | 4.0700% | Program-computed from the quote, or agreed via RFQ |
| trade_date | 2026-11-19 | |
| period_start | 2027-02-19 (rolled) | trade_date + start offset, Modified Following |
| period_end (= settlement date) | 2027-05-19 (rolled) | period_start + tenor, Modified Following |
| year_fraction τ | 89 / 360 = 0.2472 | Actual days in period / basis |
| locked_margin | 20,000 USDC | N × initial_margin_bps |
| operator_committed | 20,000 USDC | N × operator_commit_bps |
| max_settlement | locked amounts | Settlement is capped at what each side has locked |
| status | Open / Settled / Closed / Unwound | |

**Published every business day by the operator (the daily print)**

| Field | Example | Meaning |
| --- | --- | --- |
| date | 2027-02-19 | Business day the SOFR print is for |
| rate | 4.3000% | That day's SOFR print |
| days_applied | 1 (3 for a Friday) | Calendar days the rate applies: from `date` to the next business day |

The market keeps `rate_index` (starts at 1.0 on `index_start_date`) and `last_rate_date`. Each print multiplies the index by (1 + rate × days_applied / 360) and records a checkpoint of the index for that date.

**Derived at settlement**

L = (index at period_end / index at period_start − 1) × 360 / days. settlement = N × (L − K) × τ, capped at the losing side's locked amount.

Example: N = 1,000,000, K = 4.07%, L = 4.12%, τ = 0.2472 → 123.60 USDC to the payer-fixed. Because L comes from the compounded index, a flat 4.30% print over 89 days reads back as L = 4.3224%.

## R4. Use cases

| ID | Name | Actor | What changes |
| --- | --- | --- | --- |
| UC-01 | Create market | Operator (registered) | A market exists with its conventions and risk parameters; its reserve is empty |
| UC-02 | Fund or withdraw reserve | Operator | USDC moves into or out of the reserve; withdrawals can't touch committed inventory |
| UC-03 | Publish quote | Operator | Fixed mid, spread and size limit are replaced by a fresher quote |
| UC-04 | Admit or suspend trader | Operator | A trader's eligibility is created, revoked or restored |
| UC-05 | Deposit margin | Trader | USDC moves into the trader's margin balance |
| UC-06 | Withdraw margin | Trader | Free USDC moves from margin to the trader's wallet |
| UC-07 | Open FRA at quote | Trader | A position exists at the program-computed rate; margin and inventory locked; protocol fee taken |
| UC-08 | Open FRA via RFQ | Trader, Operator | Negotiated off-chain; the trader submits the operator-co-signed deal, or accepts an offer the operator posted; a position exists as in UC-07 |
| UC-09 | Publish daily rate | Operator | That business day's SOFR print is compounded into the market's rate index and checkpointed |
| UC-10 | Settle FRA | Anyone | Settlement moves between margin and reserve; locks release |
| UC-11 | Close FRA early | Trader | Position closed at the current quote; net and fee settle now |
| UC-12 | Unwind FRA with no rate | Anyone | After the grace period with no print covering period_end, locks release with no PnL |
| UC-13 | Halt or resume market | Operator | New positions refused while halted; everything else still works |
| UC-14 | Pause or resume program | Admin | Opens refused on every market; everything else unaffected |
| UC-15 | Set config | Admin | Protocol fee and rate ceiling change |
| UC-16 | Register or deactivate operator | Admin | An operator may, or may no longer, create markets |

Steps 1–3 set the market up, 4–5 open a position (program-priced, or via RFQ), 6 the operator publishes daily prints through the period, 7 anyone settles, 8–9 return funds. The operator and trader never transact with each other directly. Every transfer is program-to-account.

### Order state machine

Happy path: REQUESTED → QUOTED → AGREED off-chain, then OPEN · FORWARD → OPEN · LIVE → SETTLED on-chain. Negotiation and amendments happen off-chain between trader and operator. The chain sees only the agreed deal, co-signed by the operator, or an operator-posted offer, or a program-priced open with no RFQ. Once Open a deal is live and can't be amended. Forward and Live are phases of one stored status, Open, separated by `period_start`.

| State | Where | Entered by | Leaves by |
| --- | --- | --- | --- |
| REQUESTED | Off-chain | Trader: request (side, notional, tenor) | Operator quotes; timeout; trader withdraws |
| QUOTED | Off-chain | Operator: rate and validity | Trader accepts; either side amends; quote expires |
| AGREED | Off-chain | Trader accepts; deal carries explicit period dates | Trader submits the operator-co-signed open before `period_start`; else expires |
| OFFER | On-chain (`Offer`) | Operator: `post_offer` | Trader accepts before `expires_at` and `period_start`; operator cancels |
| OPEN · FORWARD | On-chain | `open_position` at quote, `open_position_signed`, or `accept_offer` | Clock reaches `period_start` (→ Live); trader closes early (→ Closed) |
| OPEN · LIVE | On-chain | Clock: `period_start` reached; no instruction | Index covers the period and anyone settles (→ Settled); early close before `period_end` (→ Closed); grace elapses with no print covering `period_end` (→ Unwound) |
| SETTLED | On-chain, terminal | Anyone, once the index covers the period | — |
| CLOSED | On-chain, terminal | Trader, before `period_end`, at current quote plus fee | — |
| UNWOUND | On-chain, terminal | Anyone, after `period_end` plus grace with no covering print | — |

## R5. Requirements: market setup and operator liquidity

UC-01 create market, UC-02 fund or withdraw reserve, UC-03 publish quote. REQ-02a–d cover the program config and operator allowlist.

| ID | Type | Requirement | Traces to | Test (Given / When / Then) |
| --- | --- | --- | --- | --- |
| REQ-01 | Behaviour | When a market is created, the program shall record its benchmark, settlement mint, start offset, tenor, day-count basis, margin bps, commit bps, notional bounds, open-interest cap, quote validity, index start date, grace and fee bps. | UC-01 | Given no market, when operator O creates SOFR/USDC/3×6 with the listed parameters, then a market exists holding every one of them unchanged. |
| REQ-02 | Access | The program shall only allow a registered, active operator to create a market, and shall record that wallet as the market's sole operator. | UC-01 | Given registered operator O, when O creates a market, then its operator is O; when unregistered W creates one, it is refused. |
| REQ-03 | Refusal | If a market with the same benchmark, settlement mint, start offset and tenor already exists, the program shall refuse to create another. | UC-01 | Given SOFR/USDC/3×6 exists, when O creates it again, then creation is refused. |
| REQ-04 | Refusal | If initial_margin_bps or operator_commit_bps is zero, the program shall refuse to create the market. | UC-01 | Given margin bps = 0, then creation is refused. |
| REQ-05 | Refusal | If min_notional exceeds max_notional, the program shall refuse to create the market. | UC-01 | Given min 10,000 and max 5,000, then creation is refused. |
| REQ-06 | Behaviour | When a market is created, the program shall record its operator and an empty reserve. | UC-01, UC-02 | Given a new market created by O, then the operator is O and the reserve balance is 0. |
| REQ-07 | Behaviour | When the operator funds the reserve, the program shall move that amount of the settlement mint from the operator's wallet into the reserve. | UC-02 | Given reserve 0 and wallet 1,000,000, when O funds 600,000, then reserve 600,000 and wallet 400,000. |
| REQ-08 | Access | The program shall only allow the market's operator to fund its reserve. | UC-02 | Given operator O, when W ≠ O funds, then refused. |
| REQ-09 | Behaviour | When the operator withdraws from the reserve, the program shall move the amount from the reserve to the operator's wallet. | UC-02 | Given 600,000 with 0 committed, when O withdraws 100,000, then reserve 500,000. |
| REQ-10 | Refusal | If a withdrawal would leave the reserve below its committed amount, the program shall refuse it. | UC-02, UC-07 | Given 600,000 with 550,000 committed, when O withdraws 100,000, then refused. |
| REQ-11 | Access | The program shall only allow the market's operator to withdraw from its reserve. | UC-02 | Given O, when W ≠ O withdraws, then refused. |
| REQ-12 | Behaviour | When the operator publishes a quote, the program shall replace the market's fixed mid, half spread, max notional at quote and timestamp. | UC-03 | Given no quote, when O publishes mid 4.05%, spread 2 bp, max 2,000,000, then the market holds those values and epoch 1. |
| REQ-13 | Access | The program shall only allow the market's operator to publish a quote. | UC-03 | Given O, when W ≠ O publishes, then refused. |
| REQ-14 | Behaviour | When a quote is published, the program shall set its epoch to the previous epoch plus one. The operator does not supply the epoch. | UC-03 | Given epoch 5, when O publishes, then epoch 6; given a new market, epoch 0 until the first publish, then 1. |
| REQ-15 | Refusal | If a quote's half-spread exceeds the market's maximum spread, the program shall refuse it. | UC-03 | Given max 50 bp, when O publishes 60 bp, then refused. |
| REQ-16 | Refusal | If a quote's fixed mid is zero or above the rate ceiling, the program shall refuse it. | UC-03 | Given ceiling 25%, when O publishes 30%, then refused. |
| REQ-02a | Access | The program shall only allow the protocol admin to set the protocol fee and rate ceiling. | UC-15 | Given admin A, when W ≠ A sets the fee, then refused; when A sets 1 bp, then the fee is 1 bp. |
| REQ-02b | Access | The program shall only allow the protocol admin to register or deactivate an operator. | UC-16 | Given A, when W ≠ A registers O, then refused; when A registers O, then O is registered and active. |
| REQ-02c | Behaviour | When the admin deactivates an operator, the program shall leave that operator's existing markets, reserves and quotes unchanged, and refuse new market creation by it. | UC-16 | Given O active with market M, when A deactivates O, then M and its reserve are unchanged and O creating a second market is refused. |
| REQ-02d | Access | The program shall only allow the protocol admin to pause or resume the program. | UC-14 | Given A, when W ≠ A pauses, then refused; when A pauses, then opens are refused on every market. |

## R6. Requirements: eligibility and margin

UC-04 admit or suspend trader, UC-05 deposit margin, UC-06 withdraw margin.

| ID | Type | Requirement | Traces to | Test (Given / When / Then) |
| --- | --- | --- | --- | --- |
| REQ-17 | Behaviour | When the operator admits a wallet, the program shall record that wallet as eligible for the market. | UC-04 | Given T not eligible, when O admits T, then T is eligible. |
| REQ-18 | Behaviour | When the operator suspends a wallet, the program shall record it as not eligible while leaving its margin balance and open positions unchanged. | UC-04 | Given T eligible with 20,000 margin and one open position, when O suspends T, then T is not eligible, balance 20,000, position still open. |
| REQ-19 | Access | The program shall only allow the market's operator to admit or suspend a wallet for that market. | UC-04 | Given O, when W ≠ O admits T, then refused and T's eligibility is unchanged. |
| REQ-20 | Behaviour | When a trader deposits margin, the program shall move that amount from the trader's wallet into the trader's margin balance for the market. | UC-05 | Given T with 0 margin and 50,000 in wallet, when T deposits 20,000, then margin 20,000, wallet 30,000. |
| REQ-21 | Refusal | If the depositing wallet is not eligible, the program shall refuse the deposit. | UC-04, UC-05 | Given T not eligible, when T deposits, then refused. |
| REQ-22 | Refusal | If the deposit amount is zero, the program shall refuse it. | UC-05 | Given eligible T, when T deposits 0, then refused. |
| REQ-23 | Behaviour | When a trader withdraws margin, the program shall move the amount from the trader's free margin to the wallet. | UC-06 | Given 20,000 margin, 0 locked, when T withdraws 5,000, then margin 15,000. |
| REQ-24 | Refusal | If a withdrawal exceeds free margin (balance minus locked), the program shall refuse it. | UC-06, UC-07 | Given 20,000 margin, 20,000 locked, when T withdraws 1, then refused. |
| REQ-25 | Access | The program shall only allow the owner of a margin balance to withdraw from it. | UC-06 | Given T's balance, when W ≠ T withdraws, then refused. |
| REQ-26 | Behaviour | When a suspended trader withdraws free margin, the program shall allow it. | UC-04, UC-06 | Given T suspended with 15,000 free, when T withdraws 15,000, then the wallet gains 15,000. |

## R7. Requirements: opening an FRA

UC-07 open at quote, UC-08 open via RFQ. Worked numbers: N = 1,000,000, mid 4.05%, half-spread 2 bp, margin 2%, commit 2%, protocol fee 1 bp.

| ID | Type | Requirement | Traces to | Test (Given / When / Then) |
| --- | --- | --- | --- | --- |
| REQ-27 | Behaviour | When a trader opens pay-fixed at quote, the fixed rate shall be the quote's mid plus its half spread. | UC-07 | Given mid 4.05%, spread 2 bp, when T opens pay-fixed, then K = 4.07%. |
| REQ-28 | Behaviour | When a trader opens receive-fixed at quote, the fixed rate shall be mid minus half-spread. | UC-07 | Then K = 4.03%. |
| REQ-29 | Behaviour | When an FRA is opened, period_start = trade date + start offset and period_end = period_start + tenor, each rolled Modified Following. | UC-07, UC-08 | Given trade date 2026-11-19 on 3×6, then period_start 2027-02-19 and period_end 2027-05-19. |
| REQ-30 | Behaviour | When an FRA is opened, the year fraction shall be actual days between period dates divided by the basis. | UC-07, UC-08 | Given 89 days and basis 360, then τ = 89/360. |
| REQ-31 | Behaviour | When an FRA is opened, the program shall lock notional × initial_margin_bps of the trader's margin. | UC-07, UC-08 | Given 50,000 free, when T opens 1,000,000 at 2%, then 20,000 locked, 30,000 free. |
| REQ-32 | Behaviour | When an FRA is opened, the program shall commit notional × operator_commit_bps of the reserve. | UC-07, UC-08 | Given reserve 600,000 / 0, then 20,000 committed. |
| REQ-33 | Behaviour | When an FRA is opened, the program shall transfer notional × protocol_fee_bps from free margin to the protocol fee balance. | UC-07, UC-08 | Given fee 1 bp, then 100 USDC moves to the fee balance. |
| REQ-34 | Behaviour | When an FRA is opened, its notional shall be added to the market's open interest. | UC-07, UC-08 | Given OI 0, then OI 1,000,000. |
| REQ-35 | Refusal | If the trader is not eligible, the program shall refuse to open. | UC-04, UC-07 | Given suspended T, then refused. |
| REQ-36 | Refusal | If the quote is older than quote_validity_secs, the program shall refuse to open at quote. | UC-03, UC-07 | Given a 25-hour-old quote and 24 h validity, then refused. |
| REQ-37 | Refusal | If free margin is less than lock plus fee, the program shall refuse to open. | UC-05, UC-07 | Given 20,000 free (needs 20,100), then refused. |
| REQ-38 | Refusal | If the reserve's uncommitted balance is less than the commit, the program shall refuse to open. | UC-02, UC-07 | Given 600,000 with 590,000 committed, then refused. |
| REQ-39 | Refusal | If notional is below min or above the lesser of max_notional and max_notional_at_quote, the program shall refuse to open at quote. | UC-07 | Given max at quote 2,000,000, when T opens 2,500,000, then refused. |
| REQ-40 | Refusal | If opening would exceed open_interest_cap, the program shall refuse. | UC-07, UC-08 | Given cap 50,000,000 and OI 49,500,000, when T opens 1,000,000, then refused. |
| REQ-41 | Refusal | If the market is halted or the program paused, the program shall refuse to open by any path. | UC-13, UC-14 | Given a halted market, when T opens at quote, submits a co-signed deal or accepts an offer, then refused. |
| REQ-42–50 | Behaviour (collapsed) | The RFQ is negotiated off-chain. When a trader submits a deal that the market's operator co-signs in the same transaction, or accepts an offer the operator posted, the program shall verify the operator is the market's, the deal names this trader and market, it has not expired, now < period_start, and its period dates match the market's offset and tenor; then open a position at the deal's rate with the same locks, commit, fee and OI change as REQ-31–34 and refusals REQ-35, 37, 38, 40, 41. | UC-08 | Given a deal {pay-fixed, 3,000,000, 4.09%, expires t0+5m} co-signed by O, when T submits at t0+2m, then a position exists with K 4.09%, 60,000 locked, 60,000 committed, 300 fee; at t0+6m refused; signed by W ≠ O refused; submitted after period_start refused. |

## R8. Requirements: daily rates, settlement, early close, unwind, halt

UC-09 publish daily rate, UC-10 settle, UC-11 close early, UC-12 unwind, UC-13 halt, UC-14 pause. Worked numbers: N = 1,000,000, K = 4.07%, τ = 89/360, 20,000 locked each side.

| ID | Type | Requirement | Traces to | Test (Given / When / Then) |
| --- | --- | --- | --- | --- |
| REQ-51 | Behaviour | When the operator publishes the SOFR print for a business day, the program shall compound it into the market's rate index for the days it applies, record a checkpoint of the index for that date, and set the market's last rate date to that date. | UC-09 | Given last rate date Thursday 2027-02-18 and index I, when O publishes 4.30% for Friday 02-19, then days_applied is 3, the index is I × (1 + 0.043 × 3/360), a checkpoint for 02-19 holds it, and the last rate date is 02-19. |
| REQ-52 | Access | The program shall only allow the market's operator to publish a daily rate. | UC-09 | Given O, when W ≠ O publishes, then refused. |
| REQ-53 | Refusal | If the print's date is not the next business day after the market's last rate date (for the first print, its index start date), the program shall refuse it. A print for a date already recorded is refused by this rule. | UC-09 | Given last rate date 02-18, when O publishes for 02-22 (skipping 02-19) or again for 02-18, then refused and the index is unchanged. |
| REQ-54 | Refusal | If the print's date has not happened yet, the program shall refuse it. | UC-09 | Given today 2027-05-18, when O publishes for 2027-05-19, then refused. |
| REQ-55 | Refusal | If the print's rate is zero or above the rate ceiling, the program shall refuse it. | UC-09 | Given ceiling 25%, when O publishes 30%, then refused. |
| REQ-56 | Behaviour | When an open position is settled and L > K, the program shall move N × (L − K) × τ from the reserve to the payer-fixed's margin (or from the receiver-fixed's margin to the reserve). L is the rate implied by the index checkpoints at period_start and period_end. | UC-10 | Given pay-fixed, K 4.07%, L 4.12%, then 123.60 moves reserve → margin. |
| REQ-57 | Behaviour | When settled and L < K, the program shall move N × (K − L) × τ from the payer-fixed's margin to the reserve (or reserve → receiver-fixed's margin). | UC-10 | Given pay-fixed, K 4.07%, L 4.00%, then 173.06 moves margin → reserve. |
| REQ-58 | Behaviour | When a position is settled, the program shall cap the settlement at the losing side's locked amount. | UC-10 | Given 20,000 locked and a computed loss of 25,000, then 20,000 moves and no more. |
| REQ-59 | Behaviour | When settled, the program shall release the trader's locked margin and the reserve's committed amount and mark the position Settled. | UC-10 | Given 20,000 / 20,000, then both released net of settlement; status Settled. |
| REQ-60 | Behaviour | When settled, the program shall subtract the notional from open interest. | UC-10 | Given OI 1,000,000, then OI 0. |
| REQ-61 | Refusal | If the index has no checkpoint at the position's period_start or period_end, the program shall refuse to settle. | UC-09, UC-10 | Given prints only up to 05-18, when anyone settles a position ending 05-19, then refused. |
| REQ-62 | Refusal | If a position is not Open, the program shall refuse to settle it. | UC-10 | Given Settled, when settle is called again, then refused. |
| REQ-63 | Behaviour | When any wallet calls settle on an open position whose period the index covers, the program shall settle it. | UC-10 | Given an unrelated wallet, then it settles. |
| REQ-64 | Behaviour | When a trader closes early, the program shall settle now at N × (Q − K) × τ where Q is the opposite-side quote, and charge early_close_fee_bps × N to the reserve. | UC-11 | Given pay-fixed 4.07%, receive quote 4.10%, fee 5 bp, then 74.17 to T's margin, 500 from T's margin to the reserve, position Closed. |
| REQ-65 | Access | The program shall only allow the position's trader to close it early. | UC-11 | Given T's position, when W ≠ T closes, then refused. |
| REQ-66 | Refusal | If the quote is stale, the program shall refuse an early close. | UC-03, UC-11 | Given a stale quote, then refused. |
| REQ-67 | Refusal | If period_end has passed, the program shall refuse an early close. | UC-11 | Given period_end 2027-05-19 and today 05-20, then refused. |
| REQ-68 | Behaviour | When closed early, the program shall release locks, reduce OI and mark the position Closed as in REQ-59–60. | UC-11 | Then locks released and OI falls by the notional. |
| REQ-69 | Behaviour | When any wallet unwinds an open position after period_end + fixing_grace_days and the index has no checkpoint at period_end, the program shall release both sides' locks with no settlement and mark it Unwound. | UC-12 | Given grace 5 days, no checkpoint for 05-19, today 2027-05-25, then 20,000 back to free margin, 20,000 uncommitted, status Unwound. |
| REQ-70 | Refusal | If the grace period has not elapsed, the program shall refuse to unwind. | UC-12 | Given today 2027-05-22 and grace to 05-24, then refused. |
| REQ-71 | Refusal | If the index has a checkpoint at the position's period_end, the program shall refuse to unwind. | UC-09, UC-12 | Given a checkpoint for 05-19, then refused; settle must be used. |
| REQ-72 | Behaviour | When the operator halts a market, the program shall mark it Halted; resume returns it to Active. | UC-13 | Given Active, when O halts, then Halted; when O resumes, then Active. |
| REQ-73 | Access | The program shall only allow the market's operator to halt or resume it. | UC-13 | Given O, when W ≠ O halts, then refused. |
| REQ-74 | Behaviour | When a market is halted or the program paused, the program shall still allow settlement, unwind, early close, margin deposit and withdrawal, reserve funding and withdrawal, quote publication and daily rate prints. | UC-13, UC-14 | Given halted with an open position whose period the index covers, when settle is called, then it settles; when O publishes a quote or a daily rate, then it is recorded. |
| REQ-74a | Behaviour | When the admin pauses the program, the program shall refuse opens on every market until resumed. | UC-14 | Given paused, when T opens on any market, then refused; deposit and withdraw still succeed. |

## R9. Rules across all use cases

These hold whatever sequence of actions is taken, and become fuzz tests: random sequences of fund, withdraw, quote, deposit, open, signed open, daily rate, settle, close, unwind, halt and pause, checking each rule after every action.

| ID | Rule | Fuzz check |
| --- | --- | --- |
| REQ-75 | Settlement mint held by the program always equals Σ trader margin + reserve + protocol fees. | program token balance = Σ margin + reserve + fees |
| REQ-76 | A trader's locked margin never exceeds their balance. | locked ≤ balance |
| REQ-77 | Reserve.committed never exceeds Reserve.balance. | committed ≤ balance |
| REQ-78 | Locked margin equals the sum of locks of the trader's Open positions. | locked = Σ locks over Open |
| REQ-79 | Reserve.committed equals the sum of commits of all Open positions. | committed = Σ commits over Open |
| REQ-80 | Open interest equals the sum of notionals of Open positions. | OI = Σ notional over Open |
| REQ-81 | Never move more than a position's locked amount out of margin, nor more than its committed amount out of the reserve. | check after settle and close |
| REQ-82 | A position's fixed rate, notional, side and period dates never change after open. | snapshot at open; compare |
| REQ-83 | A recorded index checkpoint never changes, and the rate index only increases. | snapshot; compare |
| REQ-84 | Position status never moves backwards: Open → Settled / Closed / Unwound only; never out of a terminal state. | track transitions |
| REQ-85 | Never settle, close or unwind the same position twice. | terminal transitions ≤ 1 |
| REQ-86 | No wallet other than the owner reduces that owner's free margin, except settlement and early close of the owner's own positions. | track free margin vs signer |

## R10. Open decisions carried from the requirements

| Decision | Options | Requirements affected |
| --- | --- | --- |
| Settlement timing | At maturity, undiscounted (chosen) vs at period start with discounting 1/(1 + Lτ) | REQ-54, 56, 57, 64 |
| Who creates markets | A registered operator creates and controls its market; the admin only maintains the config and the operator allowlist (chosen, decision 1) | REQ-02, 06 |
| Rate publisher | Operator publishes the daily print (chosen); independent oracle on the roadmap | REQ-52 |
| Rate source | Daily prints compounded on-chain (chosen, X1) vs one compounded fixing per period | REQ-51–56, 61, 69, 71, 83 |
| Index anchor | `index_start_date` set at create_market (chosen, D2) vs first print sets it | REQ-01, 53 |
| Date rolling on-chain | Program computes Modified Following (chosen) vs caller supplies dates and the program checks bounds | REQ-29 |
| Early close pricing | Opposite-side quote (chosen) vs mid with fee only | REQ-64 |
| Margin basis | Flat bps of notional (chosen) vs DV01-based | REQ-31, 32, 58 |
| Partial settlement when capped | Cap and stop (chosen) vs record a shortfall | REQ-58, 81 |
| Fee destination | Protocol fee to the fee vault; early-close fee to the reserve (chosen, X7) | REQ-33, 64, 75 |

## R11. Work split

| Segment | Owner | Owns | Requirements | Also owns |
| --- | --- | --- | --- | --- |
| A. Market & Reserve | Ritam | Config, operator registration, create market, fund/withdraw reserve, publish quote, halt/resume, pause, eligibility | REQ-01–19, 72–74a | Date-roll helper, shared fixture, end-to-end test |
| B. Positions | Liam | Margin deposit/withdraw, open at quote, co-signed open, offers, early close | REQ-20–50, 64–68 | `fra_math`; Position state machine |
| C. Daily Rates & Settlement | Greg | Publish daily rate, settle, unwind, cap logic, keeper | REQ-51–63, 69–71 | REQ-75–86 as property / fuzz tests |

Integration risk sits at the A→B boundary (Market and Quote fields) and the B→C boundary (Position fields). The account cards in [implementation.md](implementation.md) are the contract for both.
