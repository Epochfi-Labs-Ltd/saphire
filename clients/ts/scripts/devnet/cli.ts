import { createHash } from "node:crypto";
import { parseArgs } from "node:util";
import { lamports, type Address, type KeyPairSigner } from "@solana/kit";
import { getTransferSolInstruction } from "@solana-program/system";
import {
  TOKEN_PROGRAM_ADDRESS,
  fetchMaybeToken,
  findAssociatedTokenPda,
  getCreateAssociatedTokenIdempotentInstructionAsync,
  getMintToInstruction,
} from "@solana-program/token";
import {
  Side,
  fetchMarket,
  fetchMaybeQuote,
  fetchMaybeTraderMargin,
  fetchPosition,
  fetchReserve,
  fetchTraderMargin,
  findConfigPda,
  findEligibilityPda,
  findFixingPda,
  findOperatorPdaPda,
  findQuotePda,
  findReservePda,
  findTraderMarginPda,
  getAdmitTraderInstructionAsync,
  getClosePositionInstructionAsync,
  getCreateMarketInstructionAsync,
  getDepositMarginInstruction,
  getFundReserveInstructionAsync,
  getInitConfigInstructionAsync,
  getInitTraderMarginInstructionAsync,
  getOpenPositionInstructionAsync,
  getOpenPositionSignedInstructionAsync,
  getPublishFixingInstructionAsync,
  getPublishQuoteInstructionAsync,
  getRegisterOperatorInstructionAsync,
  getSetClockOffsetInstructionAsync,
  getSettlePositionInstructionAsync,
  getUnwindPositionInstructionAsync,
  getWithdrawMarginInstruction,
  type Position,
} from "../../src/generated/index.js";
import {
  DAY,
  MARKET,
  PROGRAM,
  TRADERS,
  USDC,
  accountExists,
  annotate,
  date,
  dateTime,
  derivePeriod,
  devClockAddress,
  expectFailure,
  findMarketPda,
  findPositionPda,
  listPositions,
  loadSigner,
  parseRate,
  parseUsdc,
  pct,
  programNow,
  readDeployment,
  rpc,
  send,
  sideName,
  STATUS,
  ORIGIN,
  usdc,
  withClock,
  writeDeployment,
  readDeploymentFile,
  marketName,
  DEFAULT_MARKET,
  type MarketEntry,
  type Deployment,
} from "./lib.js";

const OPERATOR_WALLET = 5_000_000n * USDC;
const RESERVE_TARGET = 2_000_000n * USDC;
const TRADER_WALLET = 250_000n * USDC;
const MARGIN_TARGET = 100_000n * USDC;
const SOL = 1_000_000_000n;

type Actors = { admin: KeyPairSigner; operator: KeyPairSigner; traders: Record<string, KeyPairSigner>; mint: Address };

export async function actors(): Promise<Actors> {
  const [admin, operator, mintSigner, ...traders] = await Promise.all(
    ["admin", "operator", "usdc-mint", ...TRADERS].map(loadSigner),
  );
  return {
    admin,
    operator,
    mint: mintSigner.address,
    traders: Object.fromEntries(TRADERS.map((name, i) => [name, traders[i]])),
  };
}

export function traderName(d: Pick<Deployment, "traders">, address: Address): string {
  return Object.entries(d.traders).find(([, a]) => a === address)?.[0] ?? address;
}

async function traderSigner(a: Actors, ref: string): Promise<KeyPairSigner> {
  const name = /^\d+$/.test(ref) ? `trader-${ref}` : ref;
  const signer = a.traders[name];
  if (!signer) throw new Error(`unknown trader ${ref}`);
  return signer;
}

export async function wallet(owner: Address, mint: Address): Promise<Address> {
  const [ata] = await findAssociatedTokenPda({ owner, mint, tokenProgram: TOKEN_PROGRAM_ADDRESS });
  return ata;
}

export async function tokenBalance(account: Address): Promise<bigint> {
  const acc = await fetchMaybeToken(rpc, account);
  return acc.exists ? acc.data.amount : 0n;
}

export async function setup(): Promise<Deployment> {
  const a = await actors();
  const { admin, operator, mint } = a;
  const traders = Object.values(a.traders);

  for (const [who, target] of [
    [operator, SOL / 2n],
    ...traders.map((t) => [t, SOL / 10n] as const),
  ] as const) {
    const { value } = await rpc.getBalance(who.address).send();
    if (value < target / 2n) {
      await send(
        `admin: send ${Number(target - value) / 1e9} SOL to ${who === operator ? "operator" : traderName(await partial(a), who.address)}`,
        [getTransferSolInstruction({ source: admin, destination: who.address, amount: lamports(target - value) })],
        admin,
      );
    }
  }

  const [config] = await findConfigPda();
  if (!(await accountExists(config))) {
    await send(
      "admin: init_config (fee 1 bp, rate ceiling 25%)",
      [await getInitConfigInstructionAsync({ admin, mintAddress: mint, protocolFeeBps: 1, rateCeiling: 250_000n })],
      admin,
    );
  }

  const [operatorPda] = await findOperatorPdaPda({ operator: operator.address });
  if (!(await accountExists(operatorPda))) {
    await send("admin: register_operator", [await getRegisterOperatorInstructionAsync({ admin, operator })], admin);
  }

  for (const [owner, target, name] of [
    [operator.address, OPERATOR_WALLET, "operator"],
    ...traders.map((t, i) => [t.address, TRADER_WALLET, TRADERS[i]] as const),
  ] as const) {
    const ata = await wallet(owner, mint);
    const balance = await tokenBalance(ata);
    if (balance < target / 2n) {
      await send(
        `admin: mint ${usdc(target - balance)} test USDC to ${name}`,
        [
          await getCreateAssociatedTokenIdempotentInstructionAsync({ payer: admin, owner, mint }),
          getMintToInstruction({ mint, token: ata, mintAuthority: admin, amount: target - balance }),
        ],
        admin,
      );
    }
  }

  const market = await findMarketPda(mint);
  const { now } = await programNow();
  if (!(await accountExists(market))) {
    await send(
      `operator: create_market SOFR/tUSDC ${marketName()}`,
      [
        await getCreateMarketInstructionAsync({
          operator,
          settlementMint: mint,
          market,
          ...MARKET,
          keeper: operator.address,
          indexStartDate: BigInt(Math.floor(now / DAY) * DAY),
        }),
      ],
      operator,
    );
  }

  const [reserve] = await findReservePda({ market });
  const reserveState = await fetchReserve(rpc, reserve);
  if (reserveState.data.balance < RESERVE_TARGET) {
    const amount = RESERVE_TARGET - reserveState.data.balance;
    await send(
      `operator: fund_reserve ${usdc(amount)}`,
      [await getFundReserveInstructionAsync({ operator, market, settlementMint: mint, amount })],
      operator,
    );
  }

  const margins: Deployment["margins"] = {};
  for (const [i, trader] of traders.entries()) {
    const name = TRADERS[i];
    const [eligibility] = await findEligibilityPda({ market, trader: trader.address });
    if (!(await accountExists(eligibility))) {
      await send(
        `operator: admit_trader ${name}`,
        [await getAdmitTraderInstructionAsync({ operator, trader: trader.address, settlementMint: mint, market })],
        operator,
      );
    }
    const [traderMargin] = await findTraderMarginPda({ market, trader: trader.address });
    let margin = await fetchMaybeTraderMargin(rpc, traderMargin);
    if (!margin.exists) {
      await send(
        `${name}: init_trader_margin`,
        [await getInitTraderMarginInstructionAsync({ trader, market, settlementMint: mint })],
        trader,
      );
      margin = await fetchMaybeTraderMargin(rpc, traderMargin);
    }
    if (!margin.exists) throw new Error("trader margin missing after init");
    const traderWallet = await wallet(trader.address, mint);
    if (margin.data.balance < MARGIN_TARGET) {
      const amount = MARGIN_TARGET - margin.data.balance;
      await send(
        `${name}: deposit_margin ${usdc(amount)}`,
        [
          getDepositMarginInstruction({
            trader,
            traderMargin,
            marginVault: margin.data.vault,
            settlementMint: mint,
            traderTokenAccount: traderWallet,
            amount,
          }),
        ],
        trader,
      );
    }
    margins[name] = { traderMargin, marginVault: margin.data.vault, wallet: traderWallet };
  }

  const entry: MarketEntry = {
    market,
    reserve,
    reserveVault: reserveState.data.vault,
    quote: (await findQuotePda({ market }))[0],
    margins,
  };
  const existing = readDeploymentFile();
  if (marketName() !== DEFAULT_MARKET) {
    if (!existing) throw new Error(`run setup for ${DEFAULT_MARKET} first`);
    writeDeployment({ ...existing, markets: { ...existing.markets, [marketName()]: entry } });
    return readDeployment();
  }
  const d: Deployment = {
    ...(await partial(a)),
    config,
    operatorPda,
    ...entry,
    devClock: await devClockAddress(),
    ...(existing?.markets ? { markets: existing.markets } : {}),
  };
  writeDeployment(d);
  return d;
}

async function partial(a: Actors) {
  return {
    cluster: "devnet",
    programId: PROGRAM,
    usdcMint: a.mint,
    admin: a.admin.address,
    operator: a.operator.address,
    traders: Object.fromEntries(Object.entries(a.traders).map(([k, v]) => [k, v.address])),
  };
}

export async function publishQuoteIx(mid: bigint, halfSpreadBps: number, maxAtQuote = 5_000_000n * USDC, signer?: KeyPairSigner) {
  const a = await actors();
  const d = readDeployment();
  const operator = signer ?? a.operator;
  const ix = await withClock(
    await getPublishQuoteInstructionAsync({
      operator,
      market: d.market,
      fixedMid: mid,
      halfSpreadBps,
      maxNotionalAtQuote: maxAtQuote,
    }),
  );
  return { ix, signer: operator, label: `operator: publish_quote ${pct(mid)} +/- ${halfSpreadBps} bp${maxAtQuote === 5_000_000n * USDC ? "" : `, max ${usdc(maxAtQuote)}`}` };
}

export async function publishQuote(mid: bigint, halfSpreadBps: number, maxAtQuote = 5_000_000n * USDC) {
  const q = await publishQuoteIx(mid, halfSpreadBps, maxAtQuote);
  await send(q.label, [q.ix], q.signer);
}

export type Deal = { trader: string; side: Side; notional: bigint; rate: bigint; expiresInSecs: number };
export type DealOverrides = { operator?: KeyPairSigner; operatorName?: string; periodStart?: number; periodEnd?: number; expiresAt?: number };

export async function openSignedIx(deal: Deal, o: DealOverrides = {}) {
  const a = await actors();
  const d = readDeployment();
  const trader = await traderSigner(a, deal.trader);
  const { now } = await programNow();
  const period = derivePeriod(now);
  const periodStart = o.periodStart ?? period.periodStart;
  const periodEnd = o.periodEnd ?? period.periodEnd;
  const expiresAt = o.expiresAt ?? now + deal.expiresInSecs;
  const market = await fetchMarket(rpc, d.market);
  const position = await findPositionPda(d.market, trader.address, market.data.positionCount);
  const name = traderName(d, trader.address);
  const ix = await withClock(
    await getOpenPositionSignedInstructionAsync({
      trader,
      operator: o.operator ?? a.operator,
      market: d.market,
      position,
      side: deal.side,
      notional: deal.notional,
      fixedRate: deal.rate,
      periodStart: BigInt(periodStart),
      periodEnd: BigInt(periodEnd),
      expiresAt: BigInt(expiresAt),
    }),
  );
  return {
    ix,
    signer: trader,
    position,
    label: `${o.operatorName ?? "operator"} + ${name}: open_position_signed ${sideName(deal.side)} ${usdc(deal.notional)} at ${pct(deal.rate)}`,
    note: `period ${date(periodStart)} -> ${date(periodEnd)}, offer expires ${dateTime(expiresAt)}`,
  };
}

export async function openSigned(deal: Deal): Promise<Address> {
  const o = await openSignedIx(deal);
  await send(o.label, [o.ix], o.signer, o.note);
  return o.position;
}

export async function openFromQuoteIx(traderRef: string, side: Side, notional: bigint) {
  const a = await actors();
  const d = readDeployment();
  const trader = await traderSigner(a, traderRef);
  const market = await fetchMarket(rpc, d.market);
  const position = await findPositionPda(d.market, trader.address, market.data.positionCount);
  const ix = await withClock(await getOpenPositionInstructionAsync({ trader, market: d.market, position, side, notional }));
  return {
    ix,
    signer: trader,
    position,
    label: `${traderName(d, trader.address)}: open_position ${sideName(side)} ${usdc(notional)} at the operator's quote`,
  };
}

export async function openFromQuote(traderRef: string, side: Side, notional: bigint): Promise<Address> {
  const o = await openFromQuoteIx(traderRef, side, notional);
  await send(o.label, [o.ix], o.signer);
  return o.position;
}

export async function positionContext(address: Address) {
  const a = await actors();
  const d = readDeployment();
  const position = await fetchPosition(rpc, address);
  const name = traderName(d, position.data.trader);
  const margin = d.margins[name];
  if (!margin) throw new Error(`position ${address} belongs to unknown trader ${position.data.trader}`);
  return { a, d, position, name, margin };
}

export async function closeIx(address: Address, signerName?: string) {
  const { a, d, name, margin } = await positionContext(address);
  const who = signerName ?? name;
  const ix = await withClock(
    await getClosePositionInstructionAsync({
      trader: a.traders[who],
      market: d.market,
      traderMargin: margin.traderMargin,
      marginVault: margin.marginVault,
      reserveVault: d.reserveVault,
      settlementMint: d.usdcMint,
      position: address,
    }),
  );
  return { ix, signer: a.traders[who], label: `${who}: close_position ${short(address)} (${name}'s) early` };
}

export async function close(address: Address) {
  const c = await closeIx(address);
  await send(c.label, [c.ix], c.signer);
  await annotateOutcome(address);
}

export async function fixingFor(d: Deployment, p: Position): Promise<Address> {
  const [fixing] = await findFixingPda({ market: d.market, periodStart: p.periodStart, periodEnd: p.periodEnd });
  return fixing;
}

export async function publishFixing(address: Address, rate: bigint) {
  const { a, d, position } = await positionContext(address);
  const sourceHash = createHash("sha256")
    .update(`SOFR ${date(position.data.periodStart)}..${date(position.data.periodEnd)} ${rate}`)
    .digest();
  await send(
    `operator: publish_fixing ${pct(rate)} for ${date(position.data.periodStart)} -> ${date(position.data.periodEnd)}`,
    [
      await withClock(
        await getPublishFixingInstructionAsync({
          operator: a.operator,
          market: d.market,
          periodStart: position.data.periodStart,
          periodEnd: position.data.periodEnd,
          rate,
          sourceHash: new Uint8Array(sourceHash),
        }),
      ),
    ],
    a.operator,
  );
}

export async function settleIx(address: Address) {
  const { a, d, position, name, margin } = await positionContext(address);
  const ix = await withClock(
    await getSettlePositionInstructionAsync({
      market: d.market,
      reserveVault: d.reserveVault,
      traderMargin: margin.traderMargin,
      marginVault: margin.marginVault,
      settlementMint: d.usdcMint,
      position: address,
      fixing: await fixingFor(d, position.data),
    }),
  );
  return { ix, signer: a.operator, label: `keeper: settle_position ${short(address)} (${name})` };
}

export async function settle(address: Address) {
  const s = await settleIx(address);
  await send(s.label, [s.ix], s.signer);
  await annotateOutcome(address);
}

export async function unwindIx(address: Address) {
  const { d, position, margin } = await positionContext(address);
  return withClock(
    await getUnwindPositionInstructionAsync({
      market: d.market,
      traderMargin: margin.traderMargin,
      position: address,
      fixing: await fixingFor(d, position.data),
    }),
  );
}

export async function unwind(address: Address) {
  const { a, name } = await positionContext(address);
  await send(`keeper: unwind_position ${short(address)} (${name}), no fixing`, [await unwindIx(address)], a.operator, "locks released, no PnL");
}

export async function unwindTooEarly(address: Address) {
  const { a, name } = await positionContext(address);
  await expectFailure(`keeper: unwind_position ${short(address)} (${name}) inside the grace period`, "GraceNotElapsed", [await unwindIx(address)], a.operator);
}

export async function withdrawMargin(traderRef: string, amount?: bigint) {
  const a = await actors();
  const d = readDeployment();
  const trader = await traderSigner(a, traderRef);
  const name = traderName(d, trader.address);
  const margin = d.margins[name];
  const state = await fetchTraderMargin(rpc, margin.traderMargin);
  const free = state.data.balance - state.data.locked;
  const value = amount ?? free;
  await send(
    `${name}: withdraw_margin ${usdc(value)}`,
    [
      getWithdrawMarginInstruction({
        trader,
        traderMargin: margin.traderMargin,
        marginVault: margin.marginVault,
        settlementMint: d.usdcMint,
        traderTokenAccount: margin.wallet,
        amount: value,
      }),
    ],
    trader,
  );
}

export async function setClock(target: { to?: number; addDays?: number; offset?: number }) {
  const a = await actors();
  const { real, now } = await programNow();
  const offset =
    target.offset ?? (target.to !== undefined ? target.to - real : now - real + (target.addDays ?? 0) * DAY);
  await send(
    `admin: set_clock_offset -> program clock ${dateTime(real + offset)}`,
    [await getSetClockOffsetInstructionAsync({ admin: a.admin, offsetSecs: BigInt(Math.round(offset)) })],
    a.admin,
    `offset ${(offset / DAY).toFixed(2)} days`,
  );
}

async function annotateOutcome(address: Address) {
  const p = await fetchPosition(rpc, address);
  const amount = p.data.settledAmount;
  annotate(
    `${STATUS[p.data.status]}: ${amount >= 0n ? `${usdc(amount)} USDC to the trader` : `${usdc(-amount)} USDC to the reserve`}`,
  );
}

export function short(address: string) {
  return `${address.slice(0, 4)}…${address.slice(-4)}`;
}

export async function status() {
  const d = readDeployment();
  const { real, offset, now } = await programNow();
  const [market, reserve, quote] = await Promise.all([
    fetchMarket(rpc, d.market),
    fetchReserve(rpc, d.reserve),
    fetchMaybeQuote(rpc, d.quote),
  ]);
  console.log(`program ${d.programId} on ${d.cluster}`);
  console.log(`clock   real ${dateTime(real)} | offset ${(offset / DAY).toFixed(2)} days | program ${dateTime(now)}`);
  console.log(`market  ${d.market} ${marketName()} | open interest ${usdc(market.data.openInterest)} | positions ${market.data.positionCount}`);
  console.log(`reserve balance ${usdc(reserve.data.balance)} | committed ${usdc(reserve.data.committed)}`);
  if (quote.exists) {
    console.log(
      `quote   ${pct(quote.data.fixedMid)} +/- ${quote.data.halfSpreadBps} bp published ${dateTime(quote.data.publishedAt)} (${now - Number(quote.data.publishedAt) <= MARKET.quoteValiditySecs ? "fresh" : "stale"})`,
    );
  }
  for (const [name, m] of Object.entries(d.margins)) {
    const s = await fetchTraderMargin(rpc, m.traderMargin);
    console.log(
      `${name.padEnd(8)} margin ${usdc(s.data.balance).padStart(14)} | locked ${usdc(s.data.locked).padStart(13)} | wallet ${usdc(await tokenBalance(m.wallet)).padStart(14)} | open ${s.data.openPositions}`,
    );
  }
  const positions = await listPositions(d.market);
  console.log(`\n${"position".padEnd(12)} ${"trader".padEnd(9)} ${"side".padEnd(14)} ${"notional".padStart(14)} ${"K".padStart(8)} period                   status   settled`);
  for (const p of positions) {
    console.log(
      `${short(p.address).padEnd(12)} ${traderName(d, p.data.trader).padEnd(9)} ${sideName(p.data.side).padEnd(14)} ${usdc(p.data.notional).padStart(14)} ${pct(p.data.fixedRate).padStart(8)} ${date(p.data.periodStart)}->${date(p.data.periodEnd)} ${STATUS[p.data.status].padEnd(8)} ${p.data.status === 0 ? "" : usdc(p.data.settledAmount)} ${ORIGIN[p.data.origin]}`,
    );
  }
}

async function resolvePosition(ref: string): Promise<Address> {
  const [head, tail = ""] = ref.split(/…|\.\.\./);
  const matches = (await listPositions(readDeployment().market))
    .map((p) => p.address)
    .filter((a) => a.startsWith(head) && a.endsWith(tail));
  if (matches.length !== 1) throw new Error(`${matches.length} positions match ${ref}`);
  return matches[0];
}

const sideArg = (s: string) => (/^p/i.test(s) ? Side.PayFixed : Side.ReceiveFixed);

async function main() {
  const [cmd, ...rest] = process.argv.slice(2);
  const { values, positionals } = parseArgs({
    args: rest,
    allowPositionals: true,
    options: {
      trader: { type: "string", default: "1" },
      side: { type: "string", default: "pay" },
      notional: { type: "string", default: "1000000" },
      rate: { type: "string" },
      mid: { type: "string" },
      spread: { type: "string", default: "2" },
      expires: { type: "string", default: "300" },
      to: { type: "string" },
      days: { type: "string" },
      reset: { type: "boolean" },
      scenario: { type: "string" },
      amount: { type: "string" },
    },
  });
  const target = positionals[0];
  const need = () => {
    if (!target) throw new Error("position address required");
    return resolvePosition(target);
  };
  switch (cmd) {
    case "setup":
      await setup();
      await status();
      break;
    case "status":
      await status();
      break;
    case "quote":
      await publishQuote(parseRate(values.mid ?? values.rate ?? "4.05"), Number(values.spread));
      break;
    case "open":
      await openSigned({
        trader: values.trader!,
        side: sideArg(values.side!),
        notional: parseUsdc(values.notional!),
        rate: parseRate(values.rate ?? "4.07"),
        expiresInSecs: Number(values.expires),
      });
      await status();
      break;
    case "open-quote":
      await openFromQuote(values.trader!, sideArg(values.side!), parseUsdc(values.notional!));
      await status();
      break;
    case "close":
      await close(await need());
      break;
    case "time":
      if (values.reset) await setClock({ offset: 0 });
      else if (values.to) await setClock({ to: Date.parse(`${values.to}T00:00:00Z`) / 1000 + 3_600 });
      else await setClock({ addDays: Number(values.days ?? "1") });
      break;
    case "fixing":
      await publishFixing(await need(), parseRate(values.rate ?? "4.30"));
      break;
    case "settle":
      await settle(await need());
      break;
    case "unwind":
      await unwind(await need());
      break;
    case "withdraw":
      await withdrawMargin(values.trader!, values.amount ? parseUsdc(values.amount) : undefined);
      break;
    case "e2e": {
      const { e2e } = await import("./e2e.js");
      await e2e(values.scenario?.split(","));
      break;
    }
    default:
      console.log(`usage: pnpm devnet <command>

  setup                                  idempotent: config, operator, market, reserve, traders, margin
  status                                 clock, reserve, margins, positions
  quote --mid 4.05 --spread 2            operator publishes a quote
  open --trader 1 --side pay|receive --notional 1000000 --rate 4.07 [--expires 300]
                                         operator-submitted deal (operator + trader sign)
  open-quote --trader 3 --side pay --notional 500000
                                         trader takes the operator's quote
  close <position>                       close early at the current quote; <position> is an address,
                                         the 5uoT…g69r form from status, or a unique prefix
  time --days 30 | --to 2027-03-15 | --reset
                                         move the program clock (devnet build only)
  fixing <position> --rate 4.30          publish the fixing for a position's period
  settle <position>                      settle after period end
  unwind <position>                      unwind after period end + grace with no fixing
  withdraw --trader 1 [--amount 1000]    withdraw free margin
  e2e [--scenario a,b]                   scenarios: lifecycle, quote-and-close, rfq-refusals, reserve,
                                         halt-pause, settle-caps, admin; writes docs/devnet-report.md`);
  }
}

if (process.argv[1]?.endsWith("cli.ts")) {
  main()
    .then(() => process.exit(0))
    .catch((e) => {
      console.error(e instanceof Error ? e.message : e);
      process.exit(1);
    });
}
