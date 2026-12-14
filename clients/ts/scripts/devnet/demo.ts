import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createInterface, type Interface } from "node:readline/promises";
import { parseArgs } from "node:util";
import {
  appendTransactionMessageInstructions,
  compileTransaction,
  createAddressWithSeed,
  createTransactionMessage,
  decompileTransactionMessage,
  getBase64EncodedWireTransaction,
  getBase64Encoder,
  getCompiledTransactionMessageDecoder,
  getSignatureFromTransaction,
  getTransactionDecoder,
  partiallySignTransaction,
  pipe,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingDurableNonce,
  type Address,
  type KeyPairSigner,
  type Nonce as DurableNonce,
  type Transaction,
} from "@solana/kit";
import { getSetComputeUnitLimitInstruction, getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import {
  fetchMaybeNonce,
  getCreateAccountWithSeedInstruction,
  getInitializeNonceAccountInstruction,
  SYSTEM_PROGRAM_ADDRESS,
} from "@solana-program/system";
import {
  fetchMarket,
  fetchMaybeFixing,
  fetchPosition,
  fetchReserve,
  fetchTraderMargin,
  getOpenPositionSignedInstructionDataDecoder,
  Side,
  type Position,
} from "../../src/generated/index.js";
import {
  actors,
  fixingFor,
  openSignedIx,
  positionContext,
  publishFixing,
  setClock,
  settleIx,
  setup,
  short,
  tokenBalance,
  traderName,
  wallet,
  withdrawMargin,
} from "./cli.js";
import {
  confirm,
  date,
  errorCode,
  DAY,
  dateTime,
  explorer,
  KEYS_DIR,
  listPositions,
  parseRate,
  parseUsdc,
  pct,
  PROGRAM,
  programNow,
  readDeployment,
  retry,
  rpc,
  send,
  sideName,
  STATUS,
  usdc,
} from "./lib.js";

const PENDING = join(KEYS_DIR, "pending-deal.json");
const HISTORY = join(KEYS_DIR, "history");
const SINCE = join(KEYS_DIR, "pnl-since.json");

type Since = { fromNonce: number; setAt: string };
const readSince = (): Since | undefined => (existsSync(SINCE) ? (JSON.parse(readFileSync(SINCE, "utf8")) as Since) : undefined);

async function since(arg?: string) {
  if (arg === "now") {
    const market = await fetchMarket(rpc, readDeployment().market);
    const v: Since = { fromNonce: Number(market.data.positionCount), setAt: new Date().toISOString() };
    writeFileSync(SINCE, JSON.stringify(v, null, 2));
  } else if (arg === "clear") {
    if (existsSync(SINCE)) rmSync(SINCE);
  } else if (arg) {
    throw new Error("since, since now, or since clear");
  }
  const v = readSince();
  console.log(
    v
      ? `positions and realised PnL count from position #${v.fromNonce}, set ${v.setAt.slice(0, 16).replace("T", " ")} UTC (--all shows everything)`
      : "positions and realised PnL count from the first position",
  );
}
let prompt: Interface | undefined;
const color = !process.env.NO_COLOR && process.stdout.isTTY;
const paint = (code: number) => (s: string) => (color ? `\x1b[${code}m${s}\x1b[0m` : s);
const bold = paint(1);
const dim = paint(2);
const green = paint(32);
const red = paint(31);
const cyan = paint(36);
const yellow = paint(33);

const signed = (v: bigint) => (v > 0n ? green(`+${usdc(v)}`) : v < 0n ? red(`-${usdc(-v)}`) : usdc(v));
const heading = (s: string) => console.log(`\n${bold(cyan(s))}`);
const row = (label: string, value: string) => console.log(`  ${label.padEnd(22)} ${value}`);

function phase(status: number, now: number, start: number, end: number): string {
  if (status !== 0) return STATUS[status];
  if (now < start) return "Forward";
  if (now < end) return "Live";
  return "Matured";
}

const phaseColor = (p: string) => (p === "Forward" ? cyan(p) : p === "Live" ? yellow(p) : p === "Matured" ? bold(yellow(p)) : green(p));

async function balances(traderRef?: string) {
  const d = readDeployment();
  const reserve = await fetchReserve(rpc, d.reserve);
  const traders: Record<string, { margin: bigint; locked: bigint; wallet: bigint }> = {};
  for (const [name, m] of Object.entries(d.margins)) {
    if (traderRef && name !== traderRef) continue;
    const s = await fetchTraderMargin(rpc, m.traderMargin);
    traders[name] = { margin: s.data.balance, locked: s.data.locked, wallet: await tokenBalance(m.wallet) };
  }
  return { reserve: reserve.data.balance, committed: reserve.data.committed, traders };
}

async function view() {
  const d = readDeployment();
  const { now } = await programNow();
  const market = await fetchMarket(rpc, d.market);
  const b = await balances();
  const m = market.data;
  heading("Market");
  row("FRA", `SOFR ${m.startOffsetMonths}x${m.startOffsetMonths + m.tenorMonths} on test USDC (ACT/360)`);
  row("address", d.market);
  row("operator", d.operator);
  row("margin / commit", `${m.initialMarginBps / 100}% trader margin, ${m.operatorCommitBps / 100}% operator commit`);
  row("notional", `${usdc(m.minNotional)} to ${usdc(m.maxNotional)}`);
  row("open interest", usdc(m.openInterest));
  row("program clock", dateTime(now));
  heading("Operator reserve");
  row("balance", usdc(b.reserve));
  row("committed", usdc(b.committed));
  row("free", usdc(b.reserve - b.committed));
  heading("Traders");
  console.log(dim(`  ${"".padEnd(10)} ${"public key".padEnd(44)} ${"margin".padStart(14)} ${"locked".padStart(12)} ${"free".padStart(14)} ${"wallet".padStart(14)}`));
  for (const [name, t] of Object.entries(b.traders)) {
    console.log(`  ${name.padEnd(10)} ${d.traders[name].padEnd(44)} ${usdc(t.margin).padStart(14)} ${usdc(t.locked).padStart(12)} ${usdc(t.margin - t.locked).padStart(14)} ${usdc(t.wallet).padStart(14)}`);
  }
  const open = (await listPositions(d.market)).filter((p) => p.data.status === 0);
  heading(`Open positions (${open.length})`);
  if (!open.length) console.log(dim("  none"));
  for (const p of open) {
    const ph = phase(0, now, Number(p.data.periodStart), Number(p.data.periodEnd));
    console.log(
      `  ${short(p.address).padEnd(11)} ${traderName(d, p.data.trader).padEnd(9)} ${sideName(p.data.side).padEnd(13)} ${usdc(p.data.notional).padStart(15)} at ${pct(p.data.fixedRate)}  ${date(p.data.periodStart)} -> ${date(p.data.periodEnd)}  ${phaseColor(ph)}`,
    );
  }
}

type PositionRow = Awaited<ReturnType<typeof listPositions>>[number];

const sol = async (address: Address) => {
  const { value } = await retry(() => rpc.getBalance(address).send());
  return `${(Number(value) / 1e9).toFixed(4)} SOL`;
};

function positionTable(all: PositionRow[], now: number, showTrader: boolean, pnlSign: 1n | -1n, everything: boolean) {
  const d = readDeployment();
  const from = everything ? undefined : readSince();
  const rows = from ? all.filter((p) => Number(p.data.nonce) >= from.fromNonce) : all;
  const limit = everything ? Infinity : 10;
  const open = rows.filter((p) => p.data.status === 0);
  const done = rows.filter((p) => p.data.status !== 0).sort((x, y) => Number(y.data.settledAt - x.data.settledAt));
  const shown = [...open, ...done.slice(0, Math.max(0, limit - open.length))];
  const realised = done.reduce((t, p) => t + p.data.settledAmount * pnlSign, 0n);
  const scope = from ? ` since ${from.setAt.slice(0, 10)}` : everything ? " all time" : "";
  heading(`Positions${scope}: ${open.length} open, ${done.length} finished, realised PnL ${signed(realised)}`);
  if (!shown.length) return console.log(dim("  none"));
  console.log(
    dim(`  ${"position".padEnd(11)} ${showTrader ? "trader".padEnd(9) + " " : ""}${"side".padEnd(13)} ${"notional".padStart(16)} ${"K".padStart(8)}  period                    ${"phase".padEnd(8)} ${"PnL".padStart(14)}`),
  );
  for (const p of shown) {
    const ph = phase(p.data.status, now, Number(p.data.periodStart), Number(p.data.periodEnd));
    const pnl = p.data.status === 0 ? "" : signed(p.data.settledAmount * pnlSign);
    console.log(
      `  ${short(p.address).padEnd(11)} ${showTrader ? traderName(d, p.data.trader).padEnd(9) + " " : ""}${sideName(p.data.side).padEnd(13)} ${usdc(p.data.notional).padStart(16)} ${pct(p.data.fixedRate).padStart(8)}  ${date(p.data.periodStart)} -> ${date(p.data.periodEnd)}  ${phaseColor(ph).padEnd(color ? 17 : 8)} ${pnl.padStart(color ? 23 : 14)}`,
    );
  }
  if (done.length + open.length > shown.length) console.log(dim(`  … ${done.length + open.length - shown.length} older, use --all`));
}

async function viewOperator(everything: boolean) {
  const d = readDeployment();
  const { now } = await programNow();
  const market = await fetchMarket(rpc, d.market);
  const reserve = (await fetchReserve(rpc, d.reserve)).data;
  const walletAta = await wallet(d.operator, d.usdcMint);
  heading("Operator");
  row("public key", d.operator);
  row("SOL", await sol(d.operator));
  row("USDC wallet", `${usdc(await tokenBalance(walletAta))}  ${dim(walletAta)}`);
  row("market", `${d.market}  SOFR ${market.data.startOffsetMonths}x${market.data.startOffsetMonths + market.data.tenorMonths}`);
  row("open interest", usdc(market.data.openInterest));
  row("program clock", dateTime(now));
  heading("Reserve");
  row("vault", d.reserveVault);
  row("balance", usdc(reserve.balance));
  row("committed", usdc(reserve.committed));
  row("free to withdraw", usdc(reserve.balance - reserve.committed));
  positionTable(await listPositions(d.market), now, true, -1n, everything);
}

async function viewTrader(ref: string, everything: boolean) {
  const d = readDeployment();
  const name = /^\d+$/.test(ref) ? `trader-${ref}` : ref;
  const key = d.traders[name];
  const m = d.margins[name];
  if (!key || !m) throw new Error(`unknown trader ${ref}: use 1, 2 or 3`);
  const { now } = await programNow();
  const margin = (await fetchTraderMargin(rpc, m.traderMargin)).data;
  heading(`Trader ${name}`);
  row("public key", key);
  row("SOL", await sol(key));
  row("USDC wallet", `${usdc(await tokenBalance(m.wallet))}  ${dim(m.wallet)}`);
  heading("Margin account");
  row("vault", m.marginVault);
  row("balance", usdc(margin.balance));
  row("locked", usdc(margin.locked));
  row("free to withdraw", usdc(margin.balance - margin.locked));
  row("open positions", String(margin.openPositions));
  positionTable((await listPositions(d.market)).filter((p) => p.data.trader === key), now, false, 1n, everything);
}

type Pending = { wire: string; nonceAccount: Address; nonce: string; position: Address; trader: string };

const NONCE_SEED = "saphire-nonce";
const NONCE_SPACE = 80n;

async function nonceAddress(trader: Address): Promise<Address> {
  return createAddressWithSeed({ baseAddress: trader, programAddress: SYSTEM_PROGRAM_ADDRESS, seed: NONCE_SEED });
}

export async function ensureNonce(trader: KeyPairSigner, name: string): Promise<Address> {
  const address = await nonceAddress(trader.address);
  if ((await fetchMaybeNonce(rpc, address)).exists) return address;
  const rent = await retry(() => rpc.getMinimumBalanceForRentExemption(NONCE_SPACE).send());
  await send(
    `${name}: create durable nonce account ${short(address)}`,
    [
      getCreateAccountWithSeedInstruction({
        payer: trader,
        newAccount: address,
        baseAccount: trader,
        base: trader.address,
        seed: NONCE_SEED,
        amount: rent,
        space: NONCE_SPACE,
        programAddress: SYSTEM_PROGRAM_ADDRESS,
      }),
      getInitializeNonceAccountInstruction({ nonceAccount: address, nonceAuthority: trader.address }),
    ],
    trader,
  );
  return address;
}

async function propose(o: { trader: string; side: Side; notional: bigint; rate: bigint; expires: number }) {
  const a = await actors();
  const built = await openSignedIx({ trader: o.trader, side: o.side, notional: o.notional, rate: o.rate, expiresInSecs: o.expires });
  const trader = built.signer;
  const name = traderName(readDeployment(), trader.address);
  const nonceAccount = await ensureNonce(trader, name);
  const nonceState = await fetchMaybeNonce(rpc, nonceAccount);
  if (!nonceState.exists) throw new Error("nonce account missing");
  const nonce = nonceState.data.blockhash as unknown as DurableNonce;
  const message = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(trader, m),
    (m) => setTransactionMessageLifetimeUsingDurableNonce({ nonce, nonceAccountAddress: nonceAccount, nonceAuthorityAddress: trader.address }, m),
    (m) =>
      appendTransactionMessageInstructions(
        [getSetComputeUnitLimitInstruction({ units: 400_000 }), getSetComputeUnitPriceInstruction({ microLamports: 10_000n }), built.ix],
        m,
      ),
  );
  const tx = await partiallySignTransaction([trader.keyPair], compileTransaction(message));
  const pending: Pending = {
    wire: getBase64EncodedWireTransaction(tx),
    nonceAccount,
    nonce,
    position: built.position,
    trader: name,
  };
  writeFileSync(PENDING, JSON.stringify(pending, null, 2));
  const t = getOpenPositionSignedInstructionDataDecoder().decode(built.ix.data!);
  const m = (await fetchMarket(rpc, readDeployment().market)).data;
  const { now } = await programNow();
  const days = Math.round((Number(t.periodEnd) - Number(t.periodStart)) / DAY);
  heading(`${name} signs the FRA`);
  row("side", sideName(o.side));
  row("notional", usdc(o.notional));
  row("fixed rate (K)", pct(o.rate));
  row("FRA", `${m.startOffsetMonths}x${m.startOffsetMonths + m.tenorMonths}: starts ${m.startOffsetMonths} months after trade, runs ${m.tenorMonths} months`);
  row("period", `${date(t.periodStart)} -> ${date(t.periodEnd)}`);
  row("duration", `${days} days accrual (tau ${(days / 360).toFixed(6)}), starts in ${Math.round((Number(t.periodStart) - now) / DAY)} days`);
  row("offer expires", built.note.replace(/.*offer expires /, ""));
  row(`${name}`, green(`signed`));
  row("operator", yellow(`signature missing: waiting for ${short(a.operator.address)} to co-sign`));
  console.log(dim(`\n  partially signed transaction saved; it uses ${name}'s durable nonce, so it waits for the operator until the offer expires`));
}

function readPending(): { pending: Pending; tx: Transaction } {
  if (!existsSync(PENDING)) throw new Error("no proposal waiting: run `saphire propose` first");
  const pending = JSON.parse(readFileSync(PENDING, "utf8")) as Pending;
  const tx = getTransactionDecoder().decode(getBase64Encoder().encode(pending.wire)) as Transaction;
  return { pending, tx };
}

async function cosign() {
  const a = await actors();
  const { pending, tx } = readPending();
  const message = decompileTransactionMessage(getCompiledTransactionMessageDecoder().decode(tx.messageBytes));
  const ix = message.instructions.find((i) => i.programAddress === PROGRAM);
  if (!ix?.data) throw new Error("proposal has no Saphire instruction");
  const terms = getOpenPositionSignedInstructionDataDecoder().decode(ix.data);
  const { now } = await programNow();
  const market = await fetchMarket(rpc, readDeployment().market);
  heading("Operator reviews the terms in the trader-signed transaction");
  row("trader", pending.trader);
  row("side", sideName(terms.side));
  row("notional", usdc(terms.notional));
  row("fixed rate (K)", pct(terms.fixedRate));
  row("period", `${date(terms.periodStart)} -> ${date(terms.periodEnd)}`);
  row("margin to lock", usdc((terms.notional * BigInt(market.data.initialMarginBps)) / 10_000n));
  row("reserve to commit", usdc((terms.notional * BigInt(market.data.operatorCommitBps)) / 10_000n));
  row("offer valid", Number(terms.expiresAt) > now ? green("yes") : red("expired"));
  const sigs = tx.signatures as Record<string, unknown>;
  row("trader signature", sigs[Object.keys(sigs)[0]] ? green("present") : red("missing"));
  if (Number(terms.expiresAt) <= now) {
    rmSync(PENDING);
    throw new Error("the offer expired before the operator co-signed: run propose again");
  }
  const current = await fetchMaybeNonce(rpc, pending.nonceAccount);
  if (!current.exists || current.data.blockhash !== (pending.nonce as unknown as Address)) {
    rmSync(PENDING);
    throw new Error("this proposal was already submitted or replaced: run propose again");
  }
  const full = await partiallySignTransaction([a.operator.keyPair], tx);
  row("operator", green("co-signed"));
  const signature = getSignatureFromTransaction(full);
  try {
    await retry(() => rpc.sendTransaction(getBase64EncodedWireTransaction(full), { encoding: "base64", preflightCommitment: "confirmed" }).send());
    const height = await retry(() => rpc.getBlockHeight({ commitment: "confirmed" }).send());
    await confirm(signature, height + 300n);
  } catch (e) {
    throw new Error(`open_position_signed refused: ${errorCode(e)}`);
  }
  rmSync(PENDING);
  console.log(`\n  ${green("confirmed")} open_position_signed  ${dim(explorer(signature))}`);
  await deal(pending.position);
}

async function deal(address: Address) {
  const d = readDeployment();
  const p = (await fetchPosition(rpc, address)).data;
  const { now } = await programNow();
  const start = Number(p.periodStart);
  const end = Number(p.periodEnd);
  const ph = phase(p.status, now, start, end);
  const fixing = await fetchMaybeFixing(rpc, await fixingFor(d, p));
  const perBp = (p.notional * BigInt(p.dayCountDays)) / 360n / 10_000n;
  heading(`Deal ${short(address)}  ${phaseColor(ph)}`);
  row("address", address);
  row("trader", `${traderName(d, p.trader)} (${p.origin === 1 ? "RFQ, operator co-signed" : "at the quote"})`);
  row("side", sideName(p.side));
  row("notional", usdc(p.notional));
  row("fixed rate (K)", pct(p.fixedRate));
  row("traded", dateTime(p.tradeDate));
  row("period", `${date(start)} -> ${date(end)}  (${p.dayCountDays} days ACT/360)`);
  row("program clock", dateTime(now));
  if (p.status === 0) {
    const accrued = Math.max(0, Math.min(p.dayCountDays, Math.floor((now - start) / DAY)));
    const bar = "#".repeat(Math.round((accrued / p.dayCountDays) * 30)).padEnd(30, ".");
    row("accrual", `[${bar}] ${accrued}/${p.dayCountDays} days`);
  }
  row("trader margin locked", usdc(p.lockedMargin));
  row("reserve committed", usdc(p.committedReserve));
  row("PnL per 1 bp of L", `${usdc(perBp)} (${sideName(p.side) === "pay-fixed" ? "gains" : "loses"} when L > K)`);
  if (fixing.exists) row("fixing (L)", pct(fixing.data.rate));
  if (p.status !== 0) row("settled", `${signed(p.settledAmount)} to the trader`);
}

const RATE_ONE = 1_000_000n;

function accrualAmount(notional: bigint, rate: bigint, days: number): bigint {
  return (notional * rate * BigInt(days)) / (RATE_ONE * 360n);
}

function traderPnl(p: Position, l: bigint): bigint {
  const diff = p.side === Side.PayFixed ? l - p.fixedRate : p.fixedRate - l;
  const raw = (p.notional * (diff < 0n ? -diff : diff) * BigInt(p.dayCountDays)) / (RATE_ONE * 360n);
  return diff >= 0n ? (raw < p.committedReserve ? raw : p.committedReserve) : -(raw < p.lockedMargin ? raw : p.lockedMargin);
}

function breakdown(p: Position) {
  const days = p.dayCountDays;
  const tau = (days / 360).toFixed(6);
  const n = usdc(p.notional).replace(/\.0+$/, "");
  const pay = p.side === Side.PayFixed;
  heading("Accrual breakdown");
  row("accrual period", `${date(p.periodStart)} -> ${date(p.periodEnd)}`);
  row("days (actual)", `${days}`);
  row("year fraction (tau)", `${days}/360 = ${tau}`);
  row("fixed leg", `N x K x tau = ${n} x ${pct(p.fixedRate)} x ${tau} = ${usdc(accrualAmount(p.notional, p.fixedRate, days))}`);
  row("floating leg", "N x L x tau, where L is the fixing published at settlement");
  row("trader receives", pay ? "floating, pays fixed: N x (L - K) x tau" : "fixed, pays floating: N x (K - L) x tau");
  row("1 bp of L", usdc(accrualAmount(p.notional, 100n, days)));
  row("caps", `trader loss <= ${usdc(p.lockedMargin)} (margin), gain <= ${usdc(p.committedReserve)} (reserve)`);
  console.log(dim(`
  ${"L".padStart(9)} ${"".padEnd(9)} ${"floating leg".padStart(16)} ${"fixed leg".padStart(16)} ${"to trader".padStart(16)}`));
  for (const bp of [-50n, -25n, 0n, 25n, 50n]) {
    const l = p.fixedRate + bp * 100n;
    const label = bp === 0n ? "(= K)" : `(${bp > 0n ? "+" : ""}${bp} bp)`;
    const pnl = traderPnl(p, l);
    console.log(
      `  ${pct(l).padStart(9)} ${label.padEnd(9)} ${usdc(accrualAmount(p.notional, l, days)).padStart(16)} ${usdc(accrualAmount(p.notional, p.fixedRate, days)).padStart(16)} ${signed(pnl).padStart(color && pnl !== 0n ? 25 : 16)}`,
    );
  }
}

async function accrue(address: Address, to: string) {
  const p = (await fetchPosition(rpc, address)).data;
  const { now } = await programNow();
  const target =
    to === "start"
      ? Number(p.periodStart) + 3_600
      : to === "mid"
        ? Math.floor((Number(p.periodStart) + Number(p.periodEnd)) / 2)
        : to === "end"
          ? Number(p.periodEnd) + 3_600
          : now + Number(to) * DAY;
  heading(`Fast-forward ${((target - now) / DAY).toFixed(0)} days${to === "start" || to === "end" ? ` to period ${to}` : to === "mid" ? " to mid-period" : ""}`);
  await setClock({ to: target });
  await deal(address);
  breakdown((await fetchPosition(rpc, address)).data);
}

async function settleDeal(address: Address, rate: bigint) {
  const { d, position, name } = await positionContext(address);
  const fixing = await fetchMaybeFixing(rpc, await fixingFor(d, position.data));
  const { now } = await programNow();
  if (now < Number(position.data.periodEnd)) {
    throw new Error(`period ends ${date(position.data.periodEnd)} and the program clock is ${dateTime(now)}: run \`pnpm demo accrue\` first`);
  }
  const before = await balances(name);
  heading("Operator publishes the fixing, keeper settles");
  if (!fixing.exists) await publishFixing(address, rate);
  else console.log(dim(`  fixing already published for this period: ${pct(fixing.data.rate)}`));
  const s = await settleIx(address);
  await send(s.label, [s.ix], s.signer);
  const after = await balances(name);
  const p = (await fetchPosition(rpc, address)).data;
  const amount = p.settledAmount;
  heading("Transfer");
  console.log(`  ${amount >= 0n ? `operator reserve  --${usdc(amount)}-->  ${name} margin` : `${name} margin  --${usdc(-amount)}-->  operator reserve`}`);
  console.log(dim(`\n  ${"".padEnd(18)} ${"before".padStart(16)} ${"after".padStart(16)} ${"change".padStart(14)}`));
  const line = (label: string, x: bigint, y: bigint) => console.log(`  ${label.padEnd(18)} ${usdc(x).padStart(16)} ${usdc(y).padStart(16)} ${signed(y - x).padStart(color ? 23 : 14)}`);
  line("operator reserve", before.reserve, after.reserve);
  line("reserve committed", before.committed, after.committed);
  line(`${name} margin`, before.traders[name].margin, after.traders[name].margin);
  line(`${name} locked`, before.traders[name].locked, after.traders[name].locked);
  console.log(`\n  ${sideName(p.side)} ${usdc(p.notional)} x (${pct(fixing.exists ? fixing.data.rate : rate)} - ${pct(p.fixedRate)}) x ${p.dayCountDays}/360 = ${signed(amount)} to the trader`);
}

async function withdraw(traderRef: string) {
  const name = /^\d+$/.test(traderRef) ? `trader-${traderRef}` : traderRef;
  const before = (await balances(name)).traders[name];
  heading(`${name} withdraws free margin`);
  await withdrawMargin(name);
  const after = (await balances(name)).traders[name];
  row("margin", `${usdc(before.margin)} -> ${usdc(after.margin)}`);
  row("wallet", `${usdc(before.wallet)} -> ${usdc(after.wallet)}  (${signed(after.wallet - before.wallet)})`);
}

async function latestOpen(): Promise<Address> {
  const open = (await listPositions(readDeployment().market)).filter((p) => p.data.status === 0);
  if (!open.length) throw new Error("no open position");
  return open.sort((x, y) => Number(y.data.tradeDate - x.data.tradeDate))[0].address;
}

async function resolve(ref?: string): Promise<Address> {
  if (!ref) return latestOpen();
  const [head, tail = ""] = ref.split(/…|\.\.\./);
  const hits = (await listPositions(readDeployment().market)).map((p) => p.address).filter((a) => a.startsWith(head) && a.endsWith(tail));
  if (hits.length !== 1) throw new Error(`${hits.length} positions match ${ref}`);
  return hits[0];
}

async function walk(o: Parameters<typeof propose>[0], rate: bigint, auto: boolean) {
  const rl = prompt ?? createInterface({ input: process.stdin, output: process.stdout });
  const pause = async (next: string) => {
    if (auto) return console.log(dim(`\n>> ${next}`));
    await rl.question(dim(`\n>> ${next}  [enter]`));
  };
  try {
    await pause("view the market, reserve and open positions");
    await view();
    await pause(`${o.trader} signs the FRA`);
    await propose(o);
    await pause("operator co-signs and submits");
    await cosign();
    const { position } = { position: await latestOpen() };
    await pause("accrue to maturity");
    await accrue(position, "end");
    await pause("publish the fixing and settle");
    await settleDeal(position, rate);
    await pause(`${o.trader} withdraws`);
    await withdraw(o.trader);
    await pause("final view");
    await view();
  } finally {
    if (rl !== prompt) rl.close();
  }
}

const COMMANDS = ["view", "view operator", "view trader", "propose", "cosign", "deal", "accrue", "settle", "withdraw", "walk", "reset", "since", "clear", "help", "exit"];

async function run(argv: string[]) {
  const [cmd, ...rest] = argv;
  const { values, positionals } = parseArgs({
    args: rest,
    allowPositionals: true,
    options: {
      trader: { type: "string", default: "1" },
      side: { type: "string", default: "pay" },
      notional: { type: "string", default: "1000000" },
      rate: { type: "string", default: "4.07" },
      fixing: { type: "string", default: "4.30" },
      expires: { type: "string", default: "300" },
      to: { type: "string", default: "end" },
      days: { type: "string" },
      auto: { type: "boolean" },
      all: { type: "boolean" },
    },
  });
  const trader = /^\d+$/.test(values.trader!) ? `trader-${values.trader}` : values.trader!;
  const terms = {
    trader,
    side: /^p/i.test(values.side!) ? Side.PayFixed : Side.ReceiveFixed,
    notional: parseUsdc(values.notional!),
    rate: parseRate(values.rate!),
    expires: Number(values.expires),
  };
  switch (cmd) {
    case "view": {
      const everything = !!values.all;
      if (positionals[0] === "operator") return viewOperator(everything);
      if (positionals[0] === "trader") return viewTrader(positionals[1] ?? values.trader!, everything);
      if (positionals[0]) throw new Error("view, view operator, or view trader <1|2|3>");
      return view();
    }
    case "reset": {
      await setup();
      const a = await actors();
      for (const [name, t] of Object.entries(a.traders)) await ensureNonce(t, name);
      await since("now");
      return view();
    }
    case "propose":
      return propose(terms);
    case "cosign":
      return cosign();
    case "deal":
      return deal(await resolve(positionals[0]));
    case "accrue":
      return accrue(await resolve(positionals[0]), values.days ?? values.to!);
    case "settle":
      return settleDeal(await resolve(positionals[0]), parseRate(positionals[1] ?? values.fixing!));
    case "withdraw":
      return withdraw(trader);
    case "since":
      return since(positionals[0]);
    case "clear":
      process.stdout.write("\x1b[2J\x1b[3J\x1b[H");
      return;
    case "walk":
      return walk(terms, parseRate(values.fixing!), !!values.auto);
    default:
      if (cmd && cmd !== "help") console.log(red(`unknown command ${cmd}`));
      console.log(`usage: saphire <command>, or saphire on its own for the saphire> prompt

  view                                   market, operator reserve, trader margins, open positions
  view operator [--all]                  operator key, SOL, USDC wallet, reserve, every trader's positions
  view trader 1 [--all]                  trader key, SOL, USDC wallet, margin account, their positions
                                         (positions since the \`since\` mark, latest 10; --all for all time)
  propose --trader 1 --side pay --notional 1000000 --rate 4.07
                                         the trader signs the FRA; the transaction waits for the operator
  cosign                                 the operator checks the terms, co-signs and submits: the deal is Forward
  deal [position]                        one deal: terms, phase, accrual, locks (default: newest open deal)
  accrue [position] [--to start|mid|end | --days 30]
                                         move the program clock forward (default: to maturity)
  settle [position] [--fixing 4.30]      operator publishes the fixing, keeper settles, shows the transfer
  withdraw --trader 1                    the trader withdraws free margin to their wallet
  walk [--fixing 4.30] [--auto]          the whole demo, pausing for enter between steps
  reset                                  between demo runs: top margins and the reserve back up,
                                         and count positions and realised PnL from here
  since [now|clear]                      count positions and realised PnL in the views from now on
  clear                                  clear the screen (or ctrl+L)
  exit                                   leave the saphire> prompt`);
  }
}

async function shell() {
  const history = existsSync(HISTORY) ? readFileSync(HISTORY, "utf8").split("\n").filter(Boolean).reverse() : [];
  const rl = createInterface({
    input: process.stdin,
    output: process.stdout,
    history,
    historySize: 500,
    completer: (line: string): [string[], string] => {
      const hits = COMMANDS.filter((c) => c.startsWith(line.trim()));
      return [hits.length ? hits : COMMANDS, line];
    },
  });
  prompt = rl;
  rl.on("history", (h: string[]) => writeFileSync(HISTORY, [...h].reverse().join("\n") + "\n"));
  console.log(`${bold(cyan("saphire"))} devnet demo: type ${bold("help")} for commands, ${bold("exit")} to leave`);
  for (;;) {
    let line: string;
    try {
      line = (await rl.question(`\n${bold(cyan("saphire>"))} `)).trim();
    } catch {
      break;
    }
    if (!line) continue;
    if (line === "exit" || line === "quit") break;
    try {
      await run(line.split(/\s+/));
    } catch (e) {
      console.error(red(e instanceof Error ? e.message : String(e)));
    }
  }
  rl.close();
}

const argv = process.argv.slice(2);
(argv.length ? run(argv) : shell())
  .then(() => process.exit(0))
  .catch((e) => {
    console.error(red(e instanceof Error ? e.message : String(e)));
    process.exit(1);
  });
