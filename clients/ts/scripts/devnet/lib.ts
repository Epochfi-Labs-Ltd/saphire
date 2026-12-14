import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  AccountRole,
  appendTransactionMessageInstructions,
  createKeyPairSignerFromBytes,
  createDefaultRpcTransport,
  createSolanaRpcFromTransport,
  createTransactionMessage,
  getAddressEncoder,
  getBase58Decoder,
  getBase64Encoder,
  getBase64EncodedWireTransaction,
  getProgramDerivedAddress,
  getSignatureFromTransaction,
  getU64Encoder,
  getU8Encoder,
  pipe,
  setTransactionMessageFeePayerSigner,
  setTransactionMessageLifetimeUsingBlockhash,
  signTransactionMessageWithSigners,
  type Address,
  type Instruction,
  type KeyPairSigner,
  type Signature,
} from "@solana/kit";
import { getSetComputeUnitLimitInstruction, getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import {
  POSITION_DISCRIMINATOR,
  SAPHIRE_PROGRAM_ADDRESS,
  fetchMaybeDevClock,
  findDevClockPda,
  getPositionDecoder,
  type Position,
} from "../../src/generated/index.js";

export const PROGRAM = SAPHIRE_PROGRAM_ADDRESS;
export const RPC_URL = process.env.SAPHIRE_RPC ?? "https://api.devnet.solana.com";
export const KEYS_DIR = process.env.SAPHIRE_KEYS ?? join(homedir(), ".config/solana/saphire-devnet");
export const HERE = dirname(fileURLToPath(import.meta.url));
export const DEPLOYMENT_FILE = join(HERE, "deployment.json");

const transport = createDefaultRpcTransport({ url: RPC_URL });
export const rpc = createSolanaRpcFromTransport(((...args: Parameters<typeof transport>) =>
  retry(() => transport(...args), 8)) as typeof transport);

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function retry<T>(fn: () => Promise<T>, attempts = 5): Promise<T> {
  for (let i = 1; ; i++) {
    try {
      return await fn();
    } catch (e) {
      const msg = String((e as Error)?.message ?? e);
      const transient = /fetch failed|429|Too Many|ECONNRESET|ETIMEDOUT|socket|network|503|502/i.test(msg);
      if (!transient || i >= attempts) throw e;
      await sleep(750 * 2 ** Math.min(i, 4));
    }
  }
}

export async function confirm(signature: Signature, lastValidBlockHeight: bigint): Promise<void> {
  for (;;) {
    const { value } = await retry(() => rpc.getSignatureStatuses([signature]).send());
    const st = value[0];
    if (st?.err) {
      const tx = await retry(() =>
        rpc.getTransaction(signature, { commitment: "confirmed", encoding: "json", maxSupportedTransactionVersion: 0 }).send(),
      );
      throw Object.assign(new Error(`transaction failed: ${JSON.stringify(st.err, (_, v) => (typeof v === "bigint" ? Number(v) : v))}`), {
        context: { logs: tx?.meta?.logMessages ?? [] },
      });
    }
    if (st?.confirmationStatus === "confirmed" || st?.confirmationStatus === "finalized") return;
    const height = await retry(() => rpc.getBlockHeight({ commitment: "confirmed" }).send());
    if (height > lastValidBlockHeight) throw new Error("blockhash expired before confirmation");
    await sleep(800);
  }
}

export const USDC = 1_000_000n;
export const RATE_SCALE = 1_000_000;
export const DAY = 86_400;

export const DEFAULT_MARKET = "3x6";
const shape = { startOffsetMonths: 3, tenorMonths: 3 };

export function parseMarket(name: string): { startOffsetMonths: number; tenorMonths: number } {
  const m = /^(\d+)x(\d+)$/i.exec(name.trim());
  if (!m) throw new Error(`market ${name}: use start x end in months, e.g. 3x6, 3x9, 6x12`);
  const start = Number(m[1]);
  const end = Number(m[2]);
  if (start < 1 || end <= start || end > 60) throw new Error(`market ${name}: need 1 <= start < end <= 60 months`);
  return { startOffsetMonths: start, tenorMonths: end - start };
}

export function selectMarket(name: string) {
  Object.assign(shape, parseMarket(name));
}

export function marketName(): string {
  return `${shape.startOffsetMonths}x${shape.startOffsetMonths + shape.tenorMonths}`;
}

export const MARKET = {
  benchmarkId: 1,
  get startOffsetMonths() {
    return shape.startOffsetMonths;
  },
  get tenorMonths() {
    return shape.tenorMonths;
  },
  dayCountBasis: 360,
  businessDayConvention: 1,
  initialMarginBps: 200,
  operatorCommitBps: 200,
  minNotional: 10_000n * USDC,
  maxNotional: 5_000_000n * USDC,
  openInterestCap: 50_000_000n * USDC,
  quoteValiditySecs: 86_400,
  fixingGraceDays: 5,
  earlyCloseFeeBps: 5,
  maxHalfSpreadBps: 10,
};

export type Role = "admin" | "operator" | "trader-1" | "trader-2" | "trader-3";
export const TRADERS = ["trader-1", "trader-2", "trader-3"] as const;

export async function loadSigner(name: string): Promise<KeyPairSigner> {
  const path = join(KEYS_DIR, `${name}.json`);
  if (!existsSync(path)) throw new Error(`missing keypair ${path}`);
  const bytes = new Uint8Array(JSON.parse(readFileSync(path, "utf8")));
  return createKeyPairSignerFromBytes(bytes);
}

export async function loadAddress(name: string): Promise<Address> {
  return (await loadSigner(name)).address;
}

export type Deployment = {
  cluster: string;
  programId: Address;
  usdcMint: Address;
  admin: Address;
  operator: Address;
  traders: Record<string, Address>;
  config: Address;
  operatorPda: Address;
  market: Address;
  reserve: Address;
  reserveVault: Address;
  quote: Address;
  devClock: Address;
  margins: Record<string, { traderMargin: Address; marginVault: Address; wallet: Address }>;
  markets?: Record<string, MarketEntry>;
};

export type MarketEntry = Pick<Deployment, "market" | "reserve" | "reserveVault" | "quote" | "margins">;

export function readDeploymentFile(): Deployment | undefined {
  return existsSync(DEPLOYMENT_FILE) ? JSON.parse(readFileSync(DEPLOYMENT_FILE, "utf8")) : undefined;
}

export function readDeployment(): Deployment {
  const d = readDeploymentFile();
  if (!d) throw new Error("no deployment.json: run `pnpm devnet setup` first");
  const name = marketName();
  if (name === DEFAULT_MARKET) return d;
  const entry = d.markets?.[name];
  if (!entry) throw new Error(`market ${name} isn't set up yet`);
  return { ...d, ...entry };
}

export function knownMarkets(): string[] {
  const d = readDeploymentFile();
  return d ? [DEFAULT_MARKET, ...Object.keys(d.markets ?? {})] : [DEFAULT_MARKET];
}

export function writeDeployment(d: Deployment) {
  writeFileSync(DEPLOYMENT_FILE, JSON.stringify(d, null, 2) + "\n");
}

export async function findMarketPda(mint: Address): Promise<Address> {
  const [pda] = await getProgramDerivedAddress({
    programAddress: PROGRAM,
    seeds: [
      "market",
      getU8Encoder().encode(MARKET.benchmarkId),
      getAddressEncoder().encode(mint),
      getU8Encoder().encode(MARKET.startOffsetMonths),
      getU8Encoder().encode(MARKET.tenorMonths),
    ],
  });
  return pda;
}

export async function findPositionPda(market: Address, trader: Address, nonce: bigint): Promise<Address> {
  const [pda] = await getProgramDerivedAddress({
    programAddress: PROGRAM,
    seeds: ["position", getAddressEncoder().encode(market), getAddressEncoder().encode(trader), getU64Encoder().encode(nonce)],
  });
  return pda;
}

export async function devClockAddress(): Promise<Address> {
  return (await findDevClockPda())[0];
}

export async function withClock<T extends Instruction>(ix: T): Promise<T> {
  const devClock = await devClockAddress();
  return { ...ix, accounts: [...(ix.accounts ?? []), { address: devClock, role: AccountRole.READONLY }] };
}

export async function realNow(): Promise<number> {
  const { value } = await rpc
    .getAccountInfo("SysvarC1ock11111111111111111111111111111111" as Address, { encoding: "base64" })
    .send();
  if (!value) throw new Error("clock sysvar missing");
  const data = getBase64Encoder().encode(value.data[0]);
  return Number(new DataView(data.buffer, data.byteOffset).getBigInt64(32, true));
}

export async function clockOffset(): Promise<number> {
  const acc = await fetchMaybeDevClock(rpc, await devClockAddress());
  return acc.exists ? Number(acc.data.offsetSecs) : 0;
}

export async function programNow(): Promise<{ real: number; offset: number; now: number }> {
  const [real, offset] = await Promise.all([realNow(), clockOffset()]);
  return { real, offset, now: real + offset };
}

export type Step = {
  n: number;
  label: string;
  signature?: string;
  error?: string;
  at: number;
  note?: string;
};

export const journal: Step[] = [];
export const hooks: { afterSend?: () => Promise<void> } = {};
let stepNo = 0;

export function explorer(sig: string) {
  return `https://explorer.solana.com/tx/${sig}?cluster=devnet`;
}

export function explorerAddress(addr: string) {
  return `https://explorer.solana.com/address/${addr}?cluster=devnet`;
}

export function errorCode(e: unknown): string {
  const seen = new Set<unknown>();
  const logs: string[] = [];
  let cur: any = e;
  while (cur && !seen.has(cur)) {
    seen.add(cur);
    if (Array.isArray(cur?.context?.logs)) logs.push(...cur.context.logs);
    cur = cur.cause;
  }
  const hit = logs.join("\n").match(/Error Code: (\w+)/);
  if (hit) return hit[1];
  return e instanceof Error ? e.message : String(e);
}

export async function send(label: string, ixs: Instruction[], feePayer: KeyPairSigner, note?: string): Promise<string> {
  const n = ++stepNo;
  const { value: blockhash } = await retry(() => rpc.getLatestBlockhash({ commitment: "confirmed" }).send());
  const message = pipe(
    createTransactionMessage({ version: 0 }),
    (m) => setTransactionMessageFeePayerSigner(feePayer, m),
    (m) => setTransactionMessageLifetimeUsingBlockhash(blockhash, m),
    (m) =>
      appendTransactionMessageInstructions(
        [
          getSetComputeUnitLimitInstruction({ units: 400_000 }),
          getSetComputeUnitPriceInstruction({ microLamports: 10_000n }),
          ...ixs,
        ],
        m,
      ),
  );
  const tx = await signTransactionMessageWithSigners(message);
  const signature = getSignatureFromTransaction(tx);
  try {
    const wire = getBase64EncodedWireTransaction(tx);
    await retry(() => rpc.sendTransaction(wire, { encoding: "base64", preflightCommitment: "confirmed" }).send());
    await confirm(signature, blockhash.lastValidBlockHeight);
  } catch (e) {
    const code = errorCode(e);
    journal.push({ n, label, error: code, at: Date.now(), note });
    throw new ProgramFailure(label, code);
  }
  journal.push({ n, label, signature, at: Date.now(), note });
  console.log(`== ${String(n).padStart(2)}. ${label}${note ? `  (${note})` : ""}\n      ${explorer(signature)}`);
  if (hooks.afterSend) await hooks.afterSend();
  return signature;
}

export function annotate(note: string) {
  const last = journal[journal.length - 1];
  if (!last) return;
  last.note = last.note ? `${last.note}; ${note}` : note;
  console.log(`      ${note}`);
}

export class ProgramFailure extends Error {
  constructor(
    public label: string,
    public code: string,
  ) {
    super(`${label} failed: ${code}`);
  }
}

export async function expectFailure(label: string, code: string, ixs: Instruction[], feePayer: KeyPairSigner) {
  try {
    await send(label, ixs, feePayer);
  } catch (e) {
    if (e instanceof ProgramFailure && e.code === code) {
      journal[journal.length - 1].note = `refused as expected: ${code}`;
      console.log(`== ${String(journal[journal.length - 1].n).padStart(2)}. ${label}\n      refused as expected: ${code}`);
      return;
    }
    throw e;
  }
  throw new Error(`${label}: expected ${code} but it succeeded`);
}

export async function accountExists(address: Address): Promise<boolean> {
  const { value } = await rpc.getAccountInfo(address, { encoding: "base64" }).send();
  return value !== null;
}

export async function listPositions(market: Address): Promise<{ address: Address; data: Position }[]> {
  const discriminator = getBase58Decoder().decode(POSITION_DISCRIMINATOR);
  const accounts = await rpc
    .getProgramAccounts(PROGRAM, {
      encoding: "base64",
      filters: [
        { memcmp: { offset: 0n, bytes: discriminator as never, encoding: "base58" } },
        { memcmp: { offset: 8n, bytes: market as never, encoding: "base58" } },
      ],
    })
    .send();
  const decoder = getPositionDecoder();
  return accounts
    .map((a) => ({
      address: a.pubkey,
      data: decoder.decode(getBase64Encoder().encode(a.account.data[0])),
    }))
    .sort((x, y) => Number(x.data.tradeDate - y.data.tradeDate) || Number(x.data.nonce - y.data.nonce));
}

export function usdc(amount: bigint | number): string {
  const v = BigInt(amount);
  const sign = v < 0n ? "-" : "";
  const abs = v < 0n ? -v : v;
  const whole = (abs / USDC).toLocaleString("en-US");
  const frac = (abs % USDC).toString().padStart(6, "0");
  return `${sign}${whole}.${frac}`;
}

export function pct(rate: bigint | number): string {
  return `${(Number(rate) / 10_000).toFixed(4)}%`;
}

export function parseRate(percent: string): bigint {
  return BigInt(Math.round(Number(percent) * 10_000));
}

export function parseUsdc(amount: string): bigint {
  return BigInt(Math.round(Number(amount.replace(/[,_]/g, "")) * 1_000_000));
}

export function date(ts: number | bigint): string {
  return new Date(Number(ts) * 1000).toISOString().slice(0, 10);
}

export function dateTime(ts: number | bigint): string {
  return new Date(Number(ts) * 1000).toISOString().replace(".000Z", "Z");
}

function dayStart(ts: number): number {
  return Math.floor(ts / DAY) * DAY;
}

function addMonths(day: number, months: number): number {
  const d = new Date(day * 1000);
  const y = d.getUTCFullYear();
  const m = d.getUTCMonth() + months;
  const lastDay = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  return Date.UTC(y, m, Math.min(d.getUTCDate(), lastDay)) / 1000;
}

function isWeekend(ts: number): boolean {
  const wd = new Date(ts * 1000).getUTCDay();
  return wd === 0 || wd === 6;
}

function modifiedFollowing(ts: number): number {
  let t = ts;
  while (isWeekend(t)) t += DAY;
  if (new Date(t * 1000).getUTCMonth() === new Date(ts * 1000).getUTCMonth()) return t;
  t = ts;
  while (isWeekend(t)) t -= DAY;
  return t;
}

export function derivePeriod(now: number): { periodStart: number; periodEnd: number } {
  const trade = dayStart(now);
  return {
    periodStart: modifiedFollowing(addMonths(trade, MARKET.startOffsetMonths)),
    periodEnd: modifiedFollowing(addMonths(trade, MARKET.startOffsetMonths + MARKET.tenorMonths)),
  };
}

export function sideName(side: number): string {
  return side === 0 ? "pay-fixed" : "receive-fixed";
}

export const STATUS = ["Open", "Closed", "Settled", "Unwound"];
export const ORIGIN = ["Quote", "Rfq", "Offer"];
