import { generateKeyPairSigner, getAddressEncoder, getProgramDerivedAddress, getU8Encoder, lamports, type Address } from "@solana/kit";
import { getTransferSolInstruction } from "@solana-program/system";
import { fetchAllToken } from "@solana-program/token";
import {
  MarketStatus,
  PositionStatus,
  Side,
  fetchAllTraderMargin,
  fetchConfig,
  fetchMarket,
  fetchOperatorData,
  fetchPosition,
  fetchReserve,
  fetchTraderMargin,
  findConfigPda,
  findOperatorPdaPda,
  getCreateMarketInstructionAsync,
  getDeactivateOperatorInstructionAsync,
  getDepositMarginInstruction,
  getFundReserveInstructionAsync,
  getHaltMarketInstructionAsync,
  getPauseProgramInstructionAsync,
  getRegisterOperatorInstructionAsync,
  getResumeMarketInstructionAsync,
  getResumeProgramInstructionAsync,
  getUpdateConfigInstructionAsync,
  getWithdrawReserveInstructionAsync,
  type Position,
} from "../../src/generated/index.js";
import {
  actors,
  close,
  closeIx,
  openFromQuote,
  openFromQuoteIx,
  openSigned,
  openSignedIx,
  publishFixing,
  publishQuote,
  publishQuoteIx,
  setClock,
  settle,
  settleIx,
  traderName,
  unwind,
  unwindIx,
  unwindTooEarly,
  withdrawMargin,
} from "./cli.js";
import {
  DAY,
  MARKET,
  PROGRAM,
  USDC,
  date,
  derivePeriod,
  expectFailure,
  listPositions,
  parseRate,
  pct,
  programNow,
  readDeployment,
  rpc,
  send,
  usdc,
  type Step,
} from "./lib.js";

export type Check = { label: string; ok: boolean; expected: string; actual: string };
export type TrackedPosition = { label: string; address: Address };

export class Ctx {
  checks: Check[] = [];
  positions: TrackedPosition[] = [];

  eq(label: string, actual: bigint | number | string | boolean, expected: bigint | number | string | boolean, fmt: (v: any) => string = String) {
    const ok = actual === expected;
    this.checks.push({ label, ok, expected: fmt(expected), actual: fmt(actual) });
    console.log(`   ${ok ? "ok  " : "FAIL"} ${label}: ${fmt(actual)}${ok ? "" : ` (expected ${fmt(expected)})`}`);
    if (!ok) throw new Error(`check failed: ${label}`);
  }

  track(label: string, address: Address) {
    this.positions.push({ label, address });
    return address;
  }
}

export type Scenario = { name: string; title: string; description: string; run: (ctx: Ctx) => Promise<void> };

const SPREAD_BP = 2;
const bp = (n: number) => BigInt(n * 100);
const N = (n: number) => BigInt(n) * USDC;

function expectedPnl(p: Position, L: bigint): bigint {
  const diff = p.side === Side.PayFixed ? L - p.fixedRate : p.fixedRate - L;
  const mag = (p.notional * (diff < 0n ? -diff : diff) * BigInt(p.dayCountDays)) / (1_000_000n * BigInt(MARKET.dayCountBasis));
  if (diff >= 0n) return mag > p.committedReserve ? p.committedReserve : mag;
  return -(mag > p.lockedMargin ? p.lockedMargin : mag);
}

function closeRate(p: Position, mid: bigint, spreadBp: number): bigint {
  return p.side === Side.PayFixed ? mid - bp(spreadBp) : mid + bp(spreadBp);
}

async function pos(address: Address) {
  return (await fetchPosition(rpc, address)).data;
}

async function checkSettled(ctx: Ctx, label: string, address: Address, status: PositionStatus, amount: bigint) {
  const p = await pos(address);
  ctx.eq(`${label} status`, PositionStatus[p.status], PositionStatus[status]);
  ctx.eq(`${label} amount (+ to trader)`, p.settledAmount, amount, usdc);
}

async function travelTo(ts: number) {
  await setClock({ to: ts });
}

async function travelDays(days: number) {
  await setClock({ addDays: days });
}

async function deposit(traderRef: string, amount: bigint) {
  const a = await actors();
  const d = readDeployment();
  const trader = a.traders[traderRef];
  const m = d.margins[traderRef];
  await send(
    `${traderRef}: deposit_margin ${usdc(amount)}`,
    [getDepositMarginInstruction({ trader, traderMargin: m.traderMargin, marginVault: m.marginVault, settlementMint: d.usdcMint, traderTokenAccount: m.wallet, amount })],
    trader,
  );
}

async function marginOf(traderRef: string) {
  return (await fetchTraderMargin(rpc, readDeployment().margins[traderRef].traderMargin)).data;
}

async function reserveState() {
  return (await fetchReserve(rpc, readDeployment().reserve)).data;
}

async function withdrawReserveIx(amount: bigint, signerName: "operator" | "trader-3" = "operator") {
  const a = await actors();
  const d = readDeployment();
  const operator = signerName === "operator" ? a.operator : a.traders[signerName];
  const ix = await getWithdrawReserveInstructionAsync({ operator, market: d.market, settlementMint: d.usdcMint, amount });
  return { ix, signer: operator, label: `${signerName}: withdraw_reserve ${usdc(amount)}` };
}

async function fundReserve(amount: bigint) {
  const a = await actors();
  const d = readDeployment();
  await send(`operator: fund_reserve ${usdc(amount)}`, [await getFundReserveInstructionAsync({ operator: a.operator, market: d.market, settlementMint: d.usdcMint, amount })], a.operator);
}

async function updateConfigIx(args: { rateCeiling?: bigint; signer?: "admin" | "operator" }) {
  const a = await actors();
  const admin = args.signer === "operator" ? a.operator : a.admin;
  const ix = await getUpdateConfigInstructionAsync({ admin, protocolFeeBps: null, rateCeiling: args.rateCeiling ?? null, paused: null });
  return { ix, signer: admin, label: `${args.signer ?? "admin"}: update_config rate ceiling ${args.rateCeiling === undefined ? "unchanged" : pct(args.rateCeiling)}` };
}

async function haltIx(resume = false) {
  const a = await actors();
  const d = readDeployment();
  const ix = resume
    ? await getResumeMarketInstructionAsync({ operator: a.operator, market: d.market })
    : await getHaltMarketInstructionAsync({ operator: a.operator, market: d.market });
  return { ix, signer: a.operator, label: `operator: ${resume ? "resume_market" : "halt_market"}` };
}

async function pauseIx(resume = false, signerName: "admin" | "operator" = "admin") {
  const a = await actors();
  const admin = signerName === "admin" ? a.admin : a.operator;
  const ix = resume ? await getResumeProgramInstructionAsync({ admin }) : await getPauseProgramInstructionAsync({ admin });
  return { ix, signer: admin, label: `${signerName}: ${resume ? "resume_program" : "pause_program"}` };
}

type Built = { ix: any; signer: any; label: string };
const run = (b: Built) => send(b.label, [b.ix], b.signer);
const refuse = (b: Built, code: string, why?: string) => expectFailure(why ? `${b.label} ${why}` : b.label, code, [b.ix], b.signer);

export async function restoreDefaults() {
  const d = readDeployment();
  const [config] = await findConfigPda();
  const cfg = (await fetchConfig(rpc, config)).data;
  if (cfg.paused) await run(await pauseIx(true));
  if (cfg.rateCeiling !== 250_000n) await run(await updateConfigIx({ rateCeiling: 250_000n }));
  const market = (await fetchMarket(rpc, d.market)).data;
  if (market.status === MarketStatus.Halted) await run(await haltIx(true));
  const reserve = await reserveState();
  if (reserve.balance < 2_000_000n * USDC) await fundReserve(2_000_000n * USDC - reserve.balance);
  for (const name of Object.keys(d.margins)) {
    const m = await marginOf(name);
    if (m.balance < 100_000n * USDC) await deposit(name, 100_000n * USDC - m.balance);
  }
}

export const invariantStats = { checks: 0, violations: [] as string[] };

export async function checkInvariants(after: string) {
  const d = readDeployment();
  const names = Object.keys(d.margins);
  const [market, reserve, positions, margins, tokens] = await Promise.all([
    fetchMarket(rpc, d.market),
    fetchReserve(rpc, d.reserve),
    listPositions(d.market),
    fetchAllTraderMargin(rpc, names.map((n) => d.margins[n].traderMargin)),
    fetchAllToken(rpc, [d.reserveVault, ...names.map((n) => d.margins[n].marginVault)]),
  ]);
  const open = positions.filter((p) => p.data.status === PositionStatus.Open);
  const sum = (xs: bigint[]) => xs.reduce((a, b) => a + b, 0n);
  const v: string[] = [];
  const r = reserve.data;
  if (tokens[0].data.amount !== r.balance) v.push(`reserve vault ${usdc(tokens[0].data.amount)} != reserve.balance ${usdc(r.balance)}`);
  if (r.committed > r.balance) v.push("reserve committed > balance (REQ-77)");
  const committed = sum(open.map((p) => p.data.committedReserve));
  if (committed !== r.committed) v.push(`reserve committed ${usdc(r.committed)} != sum of open commits ${usdc(committed)} (REQ-79)`);
  const oi = sum(open.map((p) => p.data.notional));
  if (oi !== market.data.openInterest) v.push(`open interest ${usdc(market.data.openInterest)} != sum of open notionals ${usdc(oi)} (REQ-80)`);
  names.forEach((name, i) => {
    const m = margins[i].data;
    if (tokens[i + 1].data.amount !== m.balance) v.push(`${name} vault != margin balance`);
    if (m.locked > m.balance) v.push(`${name} locked > balance (REQ-76)`);
    const locked = sum(open.filter((p) => p.data.trader === m.trader).map((p) => p.data.lockedMargin));
    if (locked !== m.locked) v.push(`${name} locked ${usdc(m.locked)} != sum of open locks ${usdc(locked)} (REQ-78)`);
  });
  invariantStats.checks += 1;
  for (const x of v) invariantStats.violations.push(`after "${after}": ${x}`);
  if (v.length) throw new Error(`invariant violated after ${after}: ${v.join("; ")}`);
}

const lifecycle: Scenario = {
  name: "lifecycle",
  title: "Full lifecycle with several traders and positions",
  description:
    "Operator-submitted RFQ deals and a quote-path open on the same trade date, a second period a week later, an early close after rates rise, a fixing and settlement at period end, and an unwind after the grace period for the period with no fixing.",
  async run(ctx) {
    const { now: t0 } = await programNow();
    await publishQuote(parseRate("4.05"), SPREAD_BP);
    const p1 = ctx.track("P1 RFQ trader-1 pay", await openSigned({ trader: "trader-1", side: Side.PayFixed, notional: N(1_000_000), rate: parseRate("4.07"), expiresInSecs: 300 }));
    const p2 = ctx.track("P2 RFQ trader-2 receive", await openSigned({ trader: "trader-2", side: Side.ReceiveFixed, notional: N(2_500_000), rate: parseRate("4.03"), expiresInSecs: 300 }));
    const p3 = ctx.track("P3 quote trader-3 pay", await openFromQuote("trader-3", Side.PayFixed, N(500_000)));
    const p4 = ctx.track("P4 RFQ trader-1 receive", await openSigned({ trader: "trader-1", side: Side.ReceiveFixed, notional: N(750_000), rate: parseRate("4.04"), expiresInSecs: 300 }));
    ctx.eq("P3 fixed rate = mid + spread", (await pos(p3)).fixedRate, parseRate("4.07"), pct);
    ctx.eq("P1 locked margin = 2% of notional", (await pos(p1)).lockedMargin, N(20_000), usdc);

    const first = derivePeriod(t0);
    let days = 7;
    while (derivePeriod(t0 + days * DAY).periodEnd === first.periodEnd) days += 1;
    await travelTo(t0 + days * DAY);
    await publishQuote(parseRate("4.10"), SPREAD_BP);
    const p5 = ctx.track("P5 RFQ trader-2 pay, later period", await openSigned({ trader: "trader-2", side: Side.PayFixed, notional: N(1_000_000), rate: parseRate("4.12"), expiresInSecs: 300 }));

    await travelTo(t0 + 28 * DAY);
    await publishQuote(parseRate("4.25"), SPREAD_BP);
    const p4Before = await pos(p4);
    await close(p4);
    await checkSettled(ctx, "P4 closed at 4.27%", p4, PositionStatus.Closed, expectedPnl(p4Before, closeRate(p4Before, parseRate("4.25"), SPREAD_BP)));

    const p1Before = await pos(p1);
    await travelTo(Number(p1Before.periodEnd) + 3_600);
    await publishFixing(p1, parseRate("4.30"));
    for (const [label, p] of [["P1", p1], ["P2", p2], ["P3", p3]] as const) {
      const before = await pos(p);
      await settle(p);
      await checkSettled(ctx, `${label} settled at 4.30%`, p, PositionStatus.Settled, expectedPnl(before, parseRate("4.30")));
    }
    await unwindTooEarly(p5);
    await travelTo(Number((await pos(p5)).periodEnd) + 5 * DAY + 3_600);
    await unwind(p5);
    await checkSettled(ctx, "P5 unwound", p5, PositionStatus.Unwound, 0n);
    await withdrawMargin("trader-3");
    ctx.eq("trader-3 margin after withdrawing everything", (await marginOf("trader-3")).balance, 0n, usdc);
  },
};

const quoteAndClose: Scenario = {
  name: "quote-and-close",
  title: "Both quote sides, early close at a gain and a loss, close refusals",
  description:
    "Traders open receive-fixed and pay-fixed at the operator's quote. After rates rise both close early: the pay-fixed side gains and the receive-fixed side loses. A third position shows the close refusals (another signer, stale quote, after period end) and is then settled.",
  async run(ctx) {
    await publishQuote(parseRate("4.05"), SPREAD_BP);
    const a = ctx.track("A quote trader-1 receive", await openFromQuote("trader-1", Side.ReceiveFixed, N(1_000_000)));
    const b = ctx.track("B quote trader-3 pay", await openFromQuote("trader-3", Side.PayFixed, N(500_000)));
    const c = ctx.track("C RFQ trader-2 pay", await openSigned({ trader: "trader-2", side: Side.PayFixed, notional: N(1_000_000), rate: parseRate("4.06"), expiresInSecs: 300 }));
    ctx.eq("A receive-fixed rate = mid - spread", (await pos(a)).fixedRate, parseRate("4.03"), pct);
    ctx.eq("B pay-fixed rate = mid + spread", (await pos(b)).fixedRate, parseRate("4.07"), pct);

    await travelDays(14);
    await publishQuote(parseRate("4.30"), SPREAD_BP);
    for (const [label, p] of [["A", a], ["B", b]] as const) {
      const before = await pos(p);
      const L = closeRate(before, parseRate("4.30"), SPREAD_BP);
      await close(p);
      const expected = expectedPnl(before, L);
      await checkSettled(ctx, `${label} closed at ${pct(L)} (${expected >= 0n ? "gain" : "loss"})`, p, PositionStatus.Closed, expected);
    }
    await refuse(await closeIx(c, "trader-1"), "NotTrader", "(not the position's trader)");
    await travelDays(2);
    await refuse(await closeIx(c), "QuoteStale", "(quote is 48 h old)");
    const cBefore = await pos(c);
    await travelTo(Number(cBefore.periodEnd) + 3_600);
    await refuse(await closeIx(c), "UseSettle", "(after period end)");
    await publishFixing(c, parseRate("4.30"));
    await settle(c);
    await checkSettled(ctx, "C settled at 4.30%", c, PositionStatus.Settled, expectedPnl(cBefore, parseRate("4.30")));
    await refuse(await settleIx(c), "NotOpen", "(second settle)");
  },
};

const rfqRefusals: Scenario = {
  name: "rfq-refusals",
  title: "RFQ and quote-path refusals",
  description:
    "Each way an operator-submitted deal or a quote-path open must be refused: expired offer, a co-signer who is not the market's operator, dates that are not the market's period, a period already started, notional outside the market bounds or the quote's size, missing free margin and a stale quote. No position is created.",
  async run(ctx) {
    const d = readDeployment();
    const a = await actors();
    const before = (await fetchMarket(rpc, d.market)).data;
    await publishQuote(parseRate("4.05"), SPREAD_BP, N(1_000_000));
    const { now } = await programNow();
    const period = derivePeriod(now);
    const deal = { trader: "trader-2", side: Side.PayFixed, notional: N(1_000_000), rate: parseRate("4.07"), expiresInSecs: 300 };
    await refuse(await openSignedIx(deal, { expiresAt: now - 60 }), "OfferExpired", "(offer expired a minute ago)");
    await refuse(await openSignedIx(deal, { operator: a.traders["trader-3"], operatorName: "trader-3" }), "NotOperator", "(co-signed by trader-3, not the operator)");
    await refuse(await openSignedIx(deal, { periodStart: period.periodStart + 7 * DAY, periodEnd: period.periodEnd + 7 * DAY }), "BadPeriod", `(period ${date(period.periodStart + 7 * DAY)}, market says ${date(period.periodStart)})`);
    await refuse(await openSignedIx(deal, { periodStart: now - DAY }), "PeriodStarted", "(period_start in the past)");
    await refuse(await openSignedIx({ ...deal, notional: N(5_000) }), "NotionalOutOfBounds", "(below the 10,000 minimum)");
    await refuse(await openSignedIx({ ...deal, notional: N(6_000_000) }), "NotionalOutOfBounds", "(above the 5,000,000 maximum)");
    await refuse(await openFromQuoteIx("trader-1", Side.PayFixed, N(2_000_000)), "NotionalOutOfBounds", "(above the quote's 1,000,000 size)");

    const m3 = await marginOf("trader-3");
    await withdrawMargin("trader-3", m3.balance - m3.locked - N(10_000));
    await refuse(await openSignedIx({ ...deal, trader: "trader-3" }), "InsufficientFreeMargin", "(10,000 free, 20,000 needed)");
    await refuse(await openFromQuoteIx("trader-3", Side.PayFixed, N(1_000_000)), "InsufficientFreeMargin", "(10,000 free, 20,000 needed)");
    await deposit("trader-3", N(100_000) - (await marginOf("trader-3")).balance);

    await travelDays(1.05);
    await refuse(await openFromQuoteIx("trader-1", Side.PayFixed, N(500_000)), "QuoteStale", "(quote is 25 h old)");
    const after = (await fetchMarket(rpc, d.market)).data;
    ctx.eq("no position created", after.positionCount, before.positionCount);
    ctx.eq("open interest unchanged", after.openInterest, before.openInterest, usdc);
  },
};

const reserve: Scenario = {
  name: "reserve",
  title: "Operator reserve: withdraw free, keep committed, refuse opens without inventory",
  description:
    "The operator withdraws reserve down to 10,000 free; a 1,000,000 open needing a 20,000 commit is refused. After refunding, an open commits 20,000, the operator withdraws exactly the uncommitted balance, and one more unit is refused. The reserve is refunded and the position closed.",
  async run(ctx) {
    await publishQuote(parseRate("4.05"), SPREAD_BP);
    let r = await reserveState();
    await run(await withdrawReserveIx(r.balance - r.committed - N(10_000)));
    r = await reserveState();
    ctx.eq("free reserve after withdrawal", r.balance - r.committed, N(10_000), usdc);
    await refuse(await openFromQuoteIx("trader-1", Side.PayFixed, N(1_000_000)), "InsufficientReserve", "(20,000 commit, 10,000 free)");
    await refuse(await withdrawReserveIx(N(20_000)), "InsufficientWithdrawable", "(only 10,000 uncommitted)");
    await fundReserve(N(2_000_000) - r.balance);
    const p = ctx.track("R quote trader-1 pay", await openFromQuote("trader-1", Side.PayFixed, N(1_000_000)));
    r = await reserveState();
    ctx.eq("committed after open", r.committed, (await pos(p)).committedReserve, usdc);
    await run(await withdrawReserveIx(r.balance - r.committed));
    r = await reserveState();
    ctx.eq("reserve balance = committed after withdrawing all free", r.balance, r.committed, usdc);
    await refuse(await withdrawReserveIx(1n), "InsufficientWithdrawable", "(nothing uncommitted)");
    await fundReserve(N(2_000_000) - r.balance);
    const before = await pos(p);
    await close(p);
    await checkSettled(ctx, "R closed at the same quote (pays the spread)", p, PositionStatus.Closed, expectedPnl(before, closeRate(before, parseRate("4.05"), SPREAD_BP)));
    ctx.eq("reserve committed back to 0", (await reserveState()).committed, 0n, usdc);
  },
};

const haltPause: Scenario = {
  name: "halt-pause",
  title: "Halt and resume market, pause and resume program",
  description:
    "While the market is halted or the program paused, opens by both paths are refused, but margin deposit and withdrawal and early close still work. Publishing a quote is also refused today, which contradicts REQ-74 (tracked in #65); the scenario records the current behaviour.",
  async run(ctx) {
    const d = readDeployment();
    await publishQuote(parseRate("4.05"), SPREAD_BP);
    const p = ctx.track("H quote trader-3 pay", await openFromQuote("trader-3", Side.PayFixed, N(500_000)));
    await run(await haltIx());
    ctx.eq("market status", MarketStatus[(await fetchMarket(rpc, d.market)).data.status], "Halted");
    await refuse(await openFromQuoteIx("trader-1", Side.PayFixed, N(500_000)), "MarketHalted", "(market halted)");
    await refuse(await openSignedIx({ trader: "trader-2", side: Side.PayFixed, notional: N(500_000), rate: parseRate("4.07"), expiresInSecs: 300 }), "MarketHalted", "(market halted)");
    await refuse(await publishQuoteIx(parseRate("4.06"), SPREAD_BP), "MarketNotActive", "(market halted; REQ-74 says allow, #65)");
    await deposit("trader-2", N(1));
    await withdrawMargin("trader-2", N(1));
    await run(await haltIx(true));
    ctx.eq("market status", MarketStatus[(await fetchMarket(rpc, d.market)).data.status], "Active");
    const q = ctx.track("Q quote trader-1 receive", await openFromQuote("trader-1", Side.ReceiveFixed, N(500_000)));

    await refuse(await pauseIx(false, "operator"), "UnauthorizedAdmin", "(operator is not the admin)");
    await run(await pauseIx());
    await refuse(await openFromQuoteIx("trader-1", Side.PayFixed, N(500_000)), "ProgramPaused", "(program paused)");
    await refuse(await openSignedIx({ trader: "trader-2", side: Side.PayFixed, notional: N(500_000), rate: parseRate("4.07"), expiresInSecs: 300 }), "ProgramPaused", "(program paused)");
    await refuse(await publishQuoteIx(parseRate("4.06"), SPREAD_BP), "ProgramPaused", "(program paused; REQ-74 says allow, #65)");
    await deposit("trader-2", N(1));
    await withdrawMargin("trader-2", N(1));
    const pBefore = await pos(p);
    await close(p);
    await checkSettled(ctx, "H closed while paused", p, PositionStatus.Closed, expectedPnl(pBefore, closeRate(pBefore, parseRate("4.05"), SPREAD_BP)));
    await run(await pauseIx(true));
    const qBefore = await pos(q);
    await close(q);
    await checkSettled(ctx, "Q closed after resume", q, PositionStatus.Closed, expectedPnl(qBefore, closeRate(qBefore, parseRate("4.05"), SPREAD_BP)));
  },
};

const settleCaps: Scenario = {
  name: "settle-caps",
  title: "Settlement caps and settle/unwind refusals",
  description:
    "A 14% fixing makes both sides' PnL exceed what was posted: the receive-fixed loser pays only its 20,000 locked margin and the pay-fixed winner receives only the reserve's 20,000 commit. Settle before a fixing exists, unwind once one exists, and a second settle are refused.",
  async run(ctx) {
    const x = ctx.track("X RFQ trader-1 receive", await openSigned({ trader: "trader-1", side: Side.ReceiveFixed, notional: N(1_000_000), rate: parseRate("4.03"), expiresInSecs: 300 }));
    const y = ctx.track("Y RFQ trader-2 pay", await openSigned({ trader: "trader-2", side: Side.PayFixed, notional: N(1_000_000), rate: parseRate("4.07"), expiresInSecs: 300 }));
    await refuse(await settleIx(x), "AccountNotInitialized", "(no fixing published yet)");
    const xBefore = await pos(x);
    const yBefore = await pos(y);
    await travelTo(Number(xBefore.periodEnd) + 5 * DAY + 3_600);
    await publishFixing(x, parseRate("14"));
    await refuse({ ix: await unwindIx(x), signer: (await actors()).operator, label: `keeper: unwind_position X` }, "FixingExists", "(a fixing exists for the period)");
    await settle(x);
    await checkSettled(ctx, "X loss capped at locked margin", x, PositionStatus.Settled, -xBefore.lockedMargin);
    await settle(y);
    await checkSettled(ctx, "Y gain capped at committed reserve", y, PositionStatus.Settled, yBefore.committedReserve);
    ctx.eq("uncapped loss exceeds locked margin", expectedPnl({ ...xBefore, lockedMargin: 1n << 62n }, parseRate("14")) < -xBefore.lockedMargin, true);
    await refuse(await settleIx(y), "NotOpen", "(second settle)");
  },
};

async function marketPda(benchmarkId: number, offset: number, tenor: number, mint: Address) {
  const [pda] = await getProgramDerivedAddress({
    programAddress: PROGRAM,
    seeds: ["market", getU8Encoder().encode(benchmarkId), getAddressEncoder().encode(mint), getU8Encoder().encode(offset), getU8Encoder().encode(tenor)],
  });
  return pda;
}

const adminFlows: Scenario = {
  name: "admin",
  title: "Admin: config, operator registration and deactivation",
  description:
    "Only the admin may change the config or pause the program. Lowering the rate ceiling makes a higher quote fail, then it is restored. A fresh operator is registered and deactivated; a second deactivation and a market creation by the deactivated operator are refused.",
  async run(ctx) {
    const a = await actors();
    const d = readDeployment();
    const [config] = await findConfigPda();
    await refuse(await updateConfigIx({ rateCeiling: 50_000n, signer: "operator" }), "UnauthorizedAccess", "(operator is not the admin)");
    await run(await updateConfigIx({ rateCeiling: 50_000n }));
    ctx.eq("rate ceiling", (await fetchConfig(rpc, config)).data.rateCeiling, 50_000n, pct);
    await refuse(await publishQuoteIx(parseRate("6"), SPREAD_BP), "RateOutOfRange", "(above the 5% ceiling)");
    await run(await updateConfigIx({ rateCeiling: 250_000n }));
    ctx.eq("rate ceiling restored", (await fetchConfig(rpc, config)).data.rateCeiling, 250_000n, pct);

    const temp = await generateKeyPairSigner();
    await send("admin: send 0.02 SOL to a new operator wallet", [getTransferSolInstruction({ source: a.admin, destination: temp.address, amount: lamports(20_000_000n) })], a.admin, temp.address);
    await refuse(
      { ix: await getRegisterOperatorInstructionAsync({ admin: a.operator, operator: temp }), signer: a.operator, label: "operator: register_operator for the new wallet" },
      "InvalidAdminKey",
      "(not the admin)",
    );
    await run({ ix: await getRegisterOperatorInstructionAsync({ admin: a.admin, operator: temp }), signer: a.admin, label: "admin: register_operator (new wallet)" });
    const [tempPda] = await findOperatorPdaPda({ operator: temp.address });
    ctx.eq("new operator active", (await fetchOperatorData(rpc, tempPda)).data.active, true);
    const deactivate = async () => ({ ix: await getDeactivateOperatorInstructionAsync({ admin: a.admin, operator: temp.address }), signer: a.admin, label: "admin: deactivate_operator (new wallet)" });
    await run(await deactivate());
    ctx.eq("new operator active", (await fetchOperatorData(rpc, tempPda)).data.active, false);
    await refuse(await deactivate(), "OperatorAlreadyDeactivated", "(again)");
    const benchmarkId = 100 + Math.floor(Math.random() * 100);
    const market = await marketPda(benchmarkId, 1, 1, d.usdcMint);
    await refuse(
      {
        ix: await getCreateMarketInstructionAsync({ operator: temp, settlementMint: d.usdcMint, market, ...MARKET, benchmarkId, startOffsetMonths: 1, tenorMonths: 1, keeper: temp.address, indexStartDate: 0n }),
        signer: temp,
        label: "deactivated operator: create_market 1x2",
      },
      "OperatorInactive",
    );
  },
};

export const SCENARIOS: Scenario[] = [lifecycle, quoteAndClose, rfqRefusals, reserve, haltPause, settleCaps, adminFlows];

export type ScenarioResult = {
  name: string;
  title: string;
  description: string;
  passed: boolean;
  error?: string;
  steps: Step[];
  resetSteps: Step[];
  checks: Check[];
  positions: { label: string; address: Address; data: Position; trader: string }[];
};

export async function finalPositions(ctx: Ctx) {
  const d = readDeployment();
  const out: ScenarioResult["positions"] = [];
  for (const t of ctx.positions) {
    const data = await pos(t.address);
    out.push({ ...t, data, trader: traderName(d, data.trader) });
  }
  return out;
}
