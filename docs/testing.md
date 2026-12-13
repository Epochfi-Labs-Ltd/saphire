# Testing

The program is tested in Rust against the compiled `.so` running in [LiteSVM](https://github.com/LiteSVM/litesvm). There is no local validator and no TypeScript test suite. `fra_math` has its own unit and property tests.

## Running

```sh
cargo build-sbf                 # writes target/deploy/saphire.so; the tests load this file
cargo test -p saphire           # program tests
cargo test -p fra_math          # pricing, dates, index, rounding
```

`cargo test` doesn't rebuild the program. After changing anything under `programs/saphire/src`, run `cargo build-sbf` again first, or the tests run against the old binary.

CI (`.github/workflows/ci.yml`) runs `cargo fmt --all -- --check`, `cargo build-sbf`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked`, using the toolchain pinned in `rust-toolchain.toml` and Solana from `Anchor.toml`.

## Layout

```
programs/saphire/tests/
  fixtures/        shared helpers, pulled in by unit/main.rs
  unit/main.rs     test binary; one `mod test_<instruction>;` per file
  unit/test_*.rs   one file per instruction (or group of instructions)
```

To add tests for a new instruction, add `unit/test_<name>.rs` and a `mod` line in `unit/main.rs`. Put helpers other files will reuse in `fixtures/<area>.rs`, and add a `pub mod` and `pub use` for it in `fixtures/mod.rs`.

## TestContext

`TestContext::new()` loads the program and funds a payer. Everything else builds on it.

| Method | Does |
|---|---|
| `ctx.send(&[ix], &[&signer])` | signs with the payer plus the extra signers and sends one transaction |
| `ctx.fetch::<T>(&address)` | reads and deserialises an Anchor account (checks the discriminator) |
| `ctx.svm` | the LiteSVM instance itself, for airdrops, sysvars and raw accounts |

LiteSVM rejects a transaction identical to one it has already seen. When you send the same instruction twice, call `ctx.svm.expire_blockhash()` before the second send. `PositionWorld::send_instruction` and `send_margin_transfer` do this for you.

## Fixture modules

| Module | Main helpers |
|---|---|
| `accounts` | `install_anchor_account(ctx, address, &value, space)` writes an account directly; `update_anchor_account::<T>(ctx, address, \|v\| …)` edits one in place |
| `operator` | `create_config` (installed mock), `operator_pda`, `register_operator_instruction`, `deactivate_operator_instruction` |
| `market` | `CreateMarketParams::new(keeper)`, `market_addresses`, `create_market_instruction`, `create_test_market` |
| `margin` | `create_test_mint`, `new_funded_trader`, `init_test_trader_margin`, `fund_token_account`, `token_balance`, deposit / withdraw helpers, `assert_fails_with` |
| `reserve` | `install_expected_usdc_mint`, `setup_test_reserve`, `fund_reserve` / `withdraw_reserve` helpers |
| `admit_trader` | `eligibility_pda`, `admit_trader_instruction` |
| `lifecycle` | installed config, operator and market, plus halt, resume, pause and resume-program instructions |
| `fixing` | installed config, operator and market for `publish_fixing`, `publish_fixing_instruction` |
| `position` | `PositionWorld`, the clock helpers and the open / close helpers (see below) |
| `clock` | `travel_to_timestamp` (forward only, advances the slot) |

## PositionWorld

`PositionWorld::new(PositionMarketParams::worked_example())` builds everything a position needs in one call:

- config (installed);
- a registered operator;
- `create_market`;
- an installed Quote published now;
- a funded reserve;
- a trader with a TraderMargin on the market and a deposit.

`worked_example()` gives:

| Setting | Value |
|---|---|
| Offset × tenor | 3 × 3 months |
| Margin | 200 bp |
| Commit | 200 bp |
| Min notional | 1,000,000 |
| Quote | 40,200 ± 5 bp (pay-fixed K 40,700, receive-fixed K 39,700) |
| Reserve | 1,000,000,000 |
| Deposit | 1,000,000 |
| Clock | 17 Nov 2026 15:00, giving the period 17 Feb → 17 May 2027, 89 days |

Change the fields before calling `new` to test other markets.

```rust
let mut world = PositionWorld::new(PositionMarketParams::worked_example());
let before = world.snapshot();

let position = open_test_position(&mut world, Side::PayFixed, 1_000_000);

let after = world.snapshot();
assert_eq!(after.margin_locked, before.margin_locked + 20_000);
world.assert_mirrors();
```

| Helper | Does |
|---|---|
| `open_test_position(world, side, N) -> Pubkey` | IX-18; panics on failure |
| `open_signed_test_position(world, deal) -> Pubkey` | IX-19, signed by trader and operator; `world.deal(side, N)` builds valid terms |
| `close_test_position(world, position)` | IX-20 |
| `world.open_position(..)`, `world.open_position_signed(..)`, `world.close_position(..)` | the same instructions, returning the result for refusal tests |
| `world.*_accounts()` + `*_instruction(..)` + `world.send_instruction(ix, signers)` | build an instruction, change an account or signer, then send it |
| `world.publish_quote(mid, spread, max)` / `install_quote(.., published_at)` | a fresh quote, or one with a chosen age |
| `world.fund_reserve(amount)` | mints to the reserve vault and adds to `Reserve.balance`, so the two stay equal |
| `set_reserve_committed`, `set_paused`, `set_market_status`, `update_market(\|m\| …)` | change state for refusal tests |
| `world.snapshot()` | margin balance, locked and open positions; reserve balance and committed; market OI and position count; vault and wallet balances |
| `world.assert_mirrors()` | `margin.balance == margin_vault` and `reserve.balance == reserve_vault` |

## Clock

Use `set_clock(ctx, ts)` or `world.set_now(ts)`. They set `Clock.unix_timestamp` directly and can move in either direction. `ts(y, m, d)` and `ts_hm(y, m, d, h, min)` give readable Unix timestamps through `fra_math::days_from_civil`.

```rust
world.set_now(ts_hm(2026, 7, 31, 15, 30));   // month-end roll case
world.publish_quote(40_200, 5, u64::MAX);     // quotes are stamped with the current time, so republish after moving the clock
```

`clock::travel_to_timestamp` moves forward only and also advances the slot. `fixing::travel_to_timestamp` sets the time and advances one slot. Use them only when a test cares about slots.

## Mocks and real instructions

Use the real instruction whenever it exists, so the test covers its checks too. Install or edit accounts directly only when:

- **the instruction doesn't exist yet:** for example `PositionWorld` installs the Quote, because `publish_quote` (#20) isn't merged;
- **you need a state the program can't reach in a few steps:** for example `update_market(|m| m.open_interest = …)`.

When you mock a balance, keep it equal to its vault (`world.fund_reserve` does this), or `assert_mirrors` will fail.

`fund_reserve` and `withdraw_reserve` only accept the mainnet USDC mint address (`EXPECTED_MINT`). Tests that call them must create that mint with `install_expected_usdc_mint` and build the market on it. `PositionWorld` uses a fresh test mint and funds the reserve directly instead.

## Writing refusal tests

```rust
assert_fails_with(world.open_position(Side::PayFixed, n + 1), "NotionalOutOfBounds");
world.open_position(Side::PayFixed, n).expect("exactly at the limit is allowed");
```

- `assert_fails_with(result, "ErrorName")` passes when the transaction failed and its logs contain the name. Anchor logs `Error Code: <Name>`, and for account constraints `ConstraintSeeds`, `ConstraintHasOne` and so on.
- **Test each limit on both sides:** one over is refused, and exactly at is allowed. Most off-by-one bugs only show at the boundary.
- **Refusal order:** set several failing conditions at once and check that the first in the card's order is reported. Then clear them one at a time.
- **Wrong accounts:** take `world.*_accounts()`, replace one address (for example with an installed copy at `Pubkey::new_unique()`), and expect the constraint error.
- **Missing signer:** build the instruction, set `is_signer = false` on that account's meta, and send without that keypair. Expect `AccountNotSigner`.

`operator::assert_error`, `lifecycle::assert_error` and `fixing::assert_fixing_error` do the same log check with a different signature. New tests should use `assert_fails_with`.

## End-to-end lifecycle

[lifecycle.md](lifecycle.md) describes the lifecycle these tests walk, and the devnet scenarios that cover the same steps.

`unit/test_lifecycle_e2e.rs` walks the whole happy path with real instructions only, nothing installed except the USDC mint at `EXPECTED_MINT`:

init_config → register_operator → create_market → fund_reserve 600,000 → publish_quote 4.05% ± 2 bp → admit_trader → init_trader_margin → deposit 50,000 → open_position pay-fixed 1,000,000 → clock to period_start → clock to period_end → publish_fixing 4.30% → settle_position (568.611111 to the trader) → withdraw_margin → withdraw_reserve.

Two more scenarios start from the same open position:

- **Close early:** clock forward 4 weeks → publish_quote 4.25% → close_position (receive-fixed 4.23% vs K 4.07%, +395.555555 to the trader) → withdraw both sides. The early-close fee isn't charged yet (#52).
- **Unwind:** clock to period_end with no fixing → unwind refused with `GraceNotElapsed` → clock past the 5-day grace → unwind_position releases both sides with no PnL → withdraw both sides.

Amounts are real USDC base units. After every step each test checks that both vaults match their mirrors and that USDC is conserved across wallets and vaults. Run them with the step log, for a demo:

```sh
cargo build-sbf && cargo test -p saphire lifecycle_open -- --nocapture --test-threads=1
```

## Position lifecycle steps

The steps a lifecycle test walks through with `PositionWorld`:

1. **Open:** `open_test_position` or `open_signed_test_position`. The position is in the Forward phase until `period_start`.
2. **Close early (optional):** `close_test_position` works any time before `period_end`, with a fresh quote.
3. **Period start:** `world.set_now(position.period_start)`. Opening a signed deal for this period is now refused with `PeriodStarted`.
4. **Period end:** `world.set_now(position.period_end)`. Closing is now refused with `UseSettle`, and a fixing can be published (`now >= period_end`).
5. **Settle or unwind:** `settle_position` (#34) or `unwind_position` (#35) once they land. Settle tests should start from `PositionWorld` and check money movement with `snapshot()` and `assert_mirrors()`.

After every step, compare snapshots and call `world.assert_mirrors()`.
