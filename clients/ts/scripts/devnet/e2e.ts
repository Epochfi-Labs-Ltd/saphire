import { type Address } from "@solana/kit";
import { fetchMaybeToken } from "@solana-program/token";
import { fetchReserve, fetchTraderMargin } from "../../src/generated/index.js";
import { setup, status } from "./cli.js";
import { hooks, journal, programNow, readDeployment, rpc, type Deployment } from "./lib.js";
import { writeReport, type Balances } from "./report.js";
import { Ctx, SCENARIOS, checkInvariants, finalPositions, invariantStats, restoreDefaults, type ScenarioResult } from "./scenarios.js";

async function balances(d: Deployment): Promise<Balances> {
  const token = async (a: Address) => {
    const acc = await fetchMaybeToken(rpc, a);
    return acc.exists ? acc.data.amount : 0n;
  };
  const reserve = await fetchReserve(rpc, d.reserve);
  const traders: Balances["traders"] = {};
  for (const [name, m] of Object.entries(d.margins)) {
    const s = await fetchTraderMargin(rpc, m.traderMargin);
    traders[name] = { margin: s.data.balance, locked: s.data.locked, wallet: await token(m.wallet) };
  }
  return { reserve: reserve.data.balance, committed: reserve.data.committed, reserveVault: await token(d.reserveVault), traders };
}

export async function e2e(only?: string[]) {
  const startedAt = new Date();
  const selected = only?.length ? SCENARIOS.filter((s) => only.includes(s.name)) : SCENARIOS;
  if (only?.length && selected.length !== only.length) {
    throw new Error(`unknown scenario; choose from ${SCENARIOS.map((s) => s.name).join(", ")}`);
  }

  console.log("\n>> setup (idempotent)");
  const setupStart = journal.length;
  const d = await setup();
  await restoreDefaults();
  const setupSteps = journal.slice(setupStart);
  await checkInvariants("setup");
  const before = await balances(d);
  const clockStart = await programNow();

  hooks.afterSend = async () => {
    const last = journal[journal.length - 1];
    await checkInvariants(last?.label ?? "?");
  };

  const results: ScenarioResult[] = [];
  for (const scenario of selected) {
    console.log(`\n>> scenario ${scenario.name}: ${scenario.title}`);
    const ctx = new Ctx();
    const from = journal.length;
    let error: string | undefined;
    try {
      await scenario.run(ctx);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      console.log(`   FAILED: ${error}`);
    }
    hooks.afterSend = undefined;
    const steps = journal.slice(from);
    const resetFrom = journal.length;
    try {
      await restoreDefaults();
    } catch (e) {
      console.log(`   restore failed: ${e instanceof Error ? e.message : e}`);
    }
    hooks.afterSend = async () => {
      const last = journal[journal.length - 1];
      await checkInvariants(last?.label ?? "?");
    };
    results.push({
      name: scenario.name,
      title: scenario.title,
      description: scenario.description,
      passed: !error && ctx.checks.every((c) => c.ok),
      error,
      steps,
      resetSteps: journal.slice(resetFrom),
      checks: ctx.checks,
      positions: await finalPositions(ctx),
    });
  }
  hooks.afterSend = undefined;

  const clockEnd = await programNow();
  const after = await balances(d);
  console.log("");
  await status();
  const path = await writeReport({
    deployment: readDeployment(),
    startedAt,
    finishedAt: new Date(),
    clockStart,
    clockEnd,
    before,
    after,
    setupSteps,
    scenarios: results,
    invariants: invariantStats,
  });
  const passed = results.filter((r) => r.passed).length;
  console.log(`\n${passed}/${results.length} scenarios passed, ${invariantStats.checks} invariant checks, ${invariantStats.violations.length} violations`);
  for (const r of results) console.log(`  ${r.passed ? "PASS" : "FAIL"}  ${r.name.padEnd(16)} ${r.checks.length} checks, ${r.steps.filter((s) => s.n && s.error).length} refusals`);
  console.log(`report written to ${path}`);
  if (passed !== results.length || invariantStats.violations.length) process.exitCode = 1;
}
