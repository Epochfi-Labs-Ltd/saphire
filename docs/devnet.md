# Devnet

Saphire runs on devnet as a separate build with its own program id, a test USDC mint, and a clock that can be moved forward for demos. The latest run's results and every address are in [devnet-report.md](devnet-report.md).

| | |
| --- | --- |
| Program id | `2yiQybNFwRifs7H8U6Xz1j6vLybpH6UTbSFLtgCBJt81` |
| Test USDC mint | `CWAvSkT5rw4tHEKC8wkwLgJDsXkpDvZQ5viHMg4wANKB` (6 decimals) |
| Upgrade and config authority | `Ekhns2fspJgiq2FBbvHLBJQ6FEQi3ACVv3HuzA1ksRBw` |
| Market | one SOFR/tUSDC 3x6 market, one operator, one reserve, three traders |

## The `devnet` feature

`cargo build-sbf --features devnet` differs from the normal build in two ways, and nothing else:

1. `declare_id!` is the devnet program id above instead of `F9Va…`.
2. It adds `set_clock_offset(offset_secs)`, an admin-only instruction (signed by `config.authority`) that stores an offset in the `dev_clock` PDA (`seeds = ["dev_clock"]`).

Every instruction that reads the time gets it from `clock::now(ctx.remaining_accounts)`. In the normal build that is `Clock::unix_timestamp`. In the devnet build, if the `dev_clock` PDA is passed as a remaining account and is initialised, its offset is added. Clients that don't pass it see real time. Time-dependent instructions are `publish_quote`, `publish_fixing`, `open_position`, `open_position_signed`, `close_position`, `settle_position` and `unwind_position`.

The default build, CI and the LiteSVM tests don't use the feature, so `set_clock_offset` and `DevClock` aren't in the mainnet program or its IDL.

## Keys

Keypairs are not in the repo. The scripts read them from `~/.config/solana/saphire-devnet/` (override with `SAPHIRE_KEYS`):

| File | Role |
| --- | --- |
| `admin.json` | deployer, upgrade authority, config authority, test USDC mint authority, pays SOL top-ups |
| `program.json` | program id keypair |
| `usdc-mint.json` | test USDC mint |
| `operator.json` | operator: market, reserve, quotes, fixings, co-signs deals |
| `trader-1.json` … `trader-3.json` | traders |

Ask the admin keyholder for these files. Never commit them.

## Build and deploy

```sh
cargo build-sbf --features devnet
K=~/.config/solana/saphire-devnet
solana program deploy target/deploy/saphire.so \
  --program-id $K/program.json --keypair $K/admin.json --upgrade-authority $K/admin.json \
  --url https://api.devnet.solana.com --with-compute-unit-price 50000 --max-sign-attempts 50
anchor idl build -p saphire -o idl/saphire-devnet.json -- --features devnet
cd clients/ts && pnpm generate      # regenerate the Codama client from the IDL
cargo build-sbf                     # rebuild the default .so before running cargo test
```

`cargo build-sbf --features devnet` overwrites `target/deploy/saphire.so`, so rebuild without the feature before running the LiteSVM tests.

## Client and scripts

`clients/ts/` holds the Codama-generated client (`src/generated`, built on `@solana/kit`) and the devnet scripts (`scripts/devnet`). Addresses from the last setup are saved in `scripts/devnet/deployment.json`.

```sh
cd clients/ts && pnpm install
pnpm devnet setup                 # idempotent: config, operator, market, reserve, test USDC, traders, margin
pnpm devnet status                # program clock, reserve, margins, every position
pnpm devnet quote --mid 4.05 --spread 2
pnpm devnet open --trader 2 --side receive --notional 2500000 --rate 4.03 --expires 300
pnpm devnet open-quote --trader 3 --side pay --notional 500000
pnpm devnet close <position>
pnpm devnet time --days 30        # or --to 2027-06-15, or --reset
pnpm devnet fixing <position> --rate 4.30
pnpm devnet settle <position>
pnpm devnet unwind <position>
pnpm devnet withdraw --trader 3
pnpm devnet e2e                   # the full scenario below; rewrites docs/devnet-report.md
```

`<position>` is a full address, the short `5uoT…g69r` form that `status` prints, or any unique prefix such as `5uoT`.

Leave the clock where the last run left it; don't `--reset` it. Periods from earlier runs already have fixings, and a reset clock would put new positions back into those periods, so `fixing` would fail. `setup` tops every trader's margin back up to 100,000 and refills the reserve, so run it before each demo.

`open` is the operator-submitted order. The operator sets the agreement (trader, side, notional, fixed rate, offer expiry), the period comes from the program clock, and both operator and trader sign `open_position_signed`. Run it as many times as you like to place several positions. `open-quote` is the other path, where the trader takes the operator's published quote.

Set `SAPHIRE_RPC` to use a different RPC endpoint. The public devnet endpoint rate-limits, so the scripts retry with backoff.

## Two-minute demo: the `saphire` CLI

`saphire` walks one FRA through its life with readable output. Install it once from `clients/ts`:

```sh
pnpm install && pnpm link-cli     # links ~/.local/bin/saphire, which needs to be on your PATH
```

Run `saphire` on its own for a `saphire>` prompt with tab completion and history (up arrow), or run any command directly as `saphire view`. `pnpm demo <command>` does the same without linking.

```
saphire> markets                      every market with the desk's quote: mid, receive-fixed and pay-fixed
                                      prices, the period if traded now, max size, free reserve
saphire> quote --market 6x12 --mid 4.15 --spread 3
                                      the operator quotes a market
saphire> market 6x12                  choose the market for this session (any start x end in months; a
                                      market that isn't on devnet yet is created and funded first)
saphire> view                         market, operator reserve, trader margins, open positions
saphire> view operator                operator public key, SOL, USDC wallet, reserve vault, all positions
saphire> view trader 1                 trader public key, SOL, USDC wallet, margin account, their positions
saphire> propose --trader 1 --side pay --notional 1000000 [--rate 4.16]
                                      the trader signs at the quoted price, or counter-proposes with --rate;
                                      the transaction waits for the operator
saphire> cosign                       the operator reads the terms from the signed transaction, compares
                                      them with its quote,
                                      co-signs and submits: the deal is Forward
saphire> deal                         terms, phase, accrual progress, locks, PnL per 1 bp
saphire> accrue                       program clock to maturity (period end): Matured, then the accrual
                                      breakdown: days, tau, fixed and floating legs, PnL at L = K +/- 25/50 bp
                                      (--to mid stops halfway to show Live, --days 30 moves 30 days)
saphire> settle --fixing 4.30         operator publishes L for the period (ignored if already published),
                                      keeper settles, shows the transfer
                                      between the operator's reserve and the trader's margin
saphire> withdraw --trader 1          margin to the trader's wallet
saphire> reset                        between runs, on every market: tops margins and the reserve back up,
                                      refreshes stale quotes,
                                      and the views count positions and PnL from here
saphire> since now                    views count positions and realised PnL from here (since clear to undo)
saphire> clear                        clear the screen (or ctrl+L)
```

Every command takes `--market 6x12` to act on another market without changing the session's. Markets are named start x end in months from the trade date: 3x6 is a 3-month period starting in 3 months, 6x12 a 6-month period starting in 6 months. Each market has its own reserve, quote and trader margin accounts. `deal`, `accrue` and `settle` find the position's market themselves.

`walk` runs the same steps, pausing for enter between each (`walk --auto` doesn't pause). The whole flow takes about 30 seconds on devnet.

`propose` signs with the trader's key only and saves the partially signed transaction next to the keys (`pending-deal.json`). The transaction uses the trader's durable nonce account (created once, at an address derived from the trader's key) instead of a recent blockhash, so it doesn't expire after a minute: it waits until the operator co-signs, or until the offer's own expiry (`--expires`, default 300 s of program time). `cosign` refuses an expired offer or a proposal that was replaced, and shows the program's error code if the transaction is refused. `deal`, `accrue` and `settle` act on the newest open deal unless you give a position. `settle` before period end is refused with a hint to run `accrue`.

## The e2e scenarios

`pnpm devnet e2e` runs every scenario in order (`--scenario a,b` runs a subset). Before the first scenario it runs setup, and between scenarios it restores defaults: market active, program unpaused, rate ceiling 25%, reserve at 2,000,000, and every trader's margin at 100,000. Each scenario asserts amounts against values computed by hand in `scenarios.ts`, and asserts the error code for each expected refusal. After every confirmed transaction the runner re-checks the invariants:

- each vault's token balance equals the recorded balance
- reserve committed equals the sum of open commits, and is at most the reserve balance
- each trader's locked margin equals the sum of their open locks, and is at most their margin balance
- open interest equals the sum of open notionals

| Scenario | What it covers |
| --- | --- |
| `lifecycle` | RFQ deals and a quote-path open on one trade date, a second period a week later, an early close after rates rise, a fixing, settlement, unwind after grace, margin withdrawal |
| `quote-and-close` | open at the quote on both sides, early close at a gain and at a loss, close refused for another signer, a stale quote or after period end, then settle and a second settle refused |
| `rfq-refusals` | expired offer, co-signer who isn't the operator, wrong period dates, period already started, notional outside the market or quote size, not enough free margin, stale quote; no position is created |
| `reserve` | withdraw free reserve, an open refused for lack of inventory, refusal to withdraw committed reserve, refund |
| `halt-pause` | opens on both paths refused while halted or paused; deposit, withdraw and close still work; quote publishing refused (REQ-74 gap, #65) |
| `settle-caps` | a 14% fixing: the loss is capped at locked margin and the gain at committed reserve; settle without a fixing, unwind with one, and a second settle are all refused |
| `admin` | config changes by the admin only, the rate ceiling enforced on quotes, operator registration and deactivation, a deactivated operator can't create a market |

The program clock only moves forward, so each run trades new periods and never hits an earlier run's fixing. A full run takes about 5 minutes on public devnet.

Flows the program doesn't support yet have no scenario: trader suspension and eligibility checks (#65), operator offers (#66), daily rate prints (#67) and fees (#52).
