// Run the generated Buttermilk TypeScript against the reviewed case grids.
// Usage: node compare/compare.mjs <buttermilk-lang checkout>

import { gunzipSync } from "node:zlib";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const checkout = process.argv[2];
if (!checkout) {
  console.error("usage: node compare/compare.mjs <buttermilk-lang checkout>");
  process.exit(2);
}
const root = resolve(import.meta.dirname, "..");
const buttermilk = join(resolve(checkout), "lean/.lake/build/bin/buttermilk");
const generator = join(resolve(checkout), "targets/typescript/buttermilk-ts.ts");
const out = mkdtempSync(join(tmpdir(), "dispatch-compare-"));

const ir = execFileSync(buttermilk, ["ir", join(root, "dispatch.bm")], { encoding: "utf8", maxBuffer: 1 << 28 });
writeFileSync(join(out, "ir.json"), ir);
execFileSync("node", [generator, join(out, "ir.json"), out]);
const bm = await import(join(out, "generated/index.ts"));

const tag = ($tag, parts = {}) => ({ $tag, ...parts });
// A stopped row is independent of remote recreation and never grants push permission.
{
  const paused = tag("trackedPaused");
  const stopped = bm.stopTrackingStep(paused, tag("stopPaused"));
  const tick = (state, millis) => bm.stopTrackingStep(state, tag("stopTime", { millis }));
  const undo = state => bm.stopTrackingStep(state, tag("undoStop"));
  const almost = tick(stopped, 4999);
  assert.deepEqual(bm.stopTrackingStep(almost, tag("hoverStopped")), almost);
  assert.deepEqual(undo(almost), paused);
  assert.deepEqual(tick(almost, 1), tag("untrackedBranch"));
  assert.deepEqual(undo(tick(stopped, 5000)), tag("untrackedBranch"));
  assert.deepEqual(tick(stopped, 0), stopped);
}
// One independent inbox row per repository and branch. Time is active time only.
for (const decision of [tag("found", { foundAt: 42n }), tag("asked")]) {
  const row = { decision, draft: tag("collapsed"), undo: tag("noUndo") };
  const step = (state, action, fields = {}) => bm.inboxStep(state, tag(action, fields));
  const ignored = step(row, "ignoreNew");
  assert.deepEqual(ignored.decision, tag("leftAlone"));
  assert.deepEqual(step(ignored, "undoIgnore"), row);
  assert.deepEqual(step(ignored, "hoverTime"), ignored);
  const almost = step(ignored, "activeTime", { millis: 4999 });
  assert.deepEqual(step(almost, "undoIgnore"), row);
  const expired = step(almost, "activeTime", { millis: 1 });
  assert.deepEqual(expired.undo, tag("noUndo"));
  assert.deepEqual(step(expired, "undoIgnore"), expired);
  // 09C: the first timer has a two-second head start. Only the second row is hovered.
  const first = step(ignored, "activeTime", { millis: 2000 });
  const second = step(row, "ignoreNew");
  const after = [step(first, "activeTime", { millis: 3000 }), step(second, "hoverTime"), row];
  assert.deepEqual(after, [expired, ignored, row]);
  assert.deepEqual(step(after[1], "undoIgnore"), row);
  const open = step(row, "chooseDestination");
  assert.deepEqual(step(open, "confirmChoice", { remotes: ["origin", "backup"] }), open);
  assert.deepEqual(step(open, "cancelChoice"), row);
  const chosen = step(open, "selectDestination", { remote: "origin", remotes: ["origin", "backup"] });
  assert.deepEqual(step(chosen, "cancelChoice"), row);
  const gone = bm.inboxPresence(tag("liveBranch", { row: chosen }), tag("localDeleted"));
  assert.deepEqual(gone, tag("deletedNotice"));
  assert.deepEqual(bm.inboxPresence(gone, tag("localDeleted")), gone);
  assert.deepEqual(bm.inboxPresence(gone, tag("dismissDeleted")), tag("absentBranch"));
  assert.deepEqual(bm.inboxPresence(tag("liveBranch", { row: chosen }), tag("dismissDeleted")), tag("liveBranch", { row: chosen }));
  const remaining = { remotes: ["backup"] };
  const removed = step(chosen, "refreshDestinations", remaining);
  assert.deepEqual(removed.draft, tag("removedRemote", { remote: "origin" }));
  assert.deepEqual(step(chosen, "confirmChoice", remaining), removed);
  assert.deepEqual(step(removed, "confirmChoice", remaining), removed);
  assert.deepEqual(step(removed, "cancelChoice"), row);
  assert.deepEqual(step(removed, "selectDestination", { ...remaining, remote: "origin" }), removed);
  const replacement = step(removed, "selectDestination", { ...remaining, remote: "backup" });
  assert.deepEqual(replacement.draft, tag("chosenRemote", { remote: "backup" }));
  const available = { remotes: ["origin", "backup"] };
  const saving = step(chosen, "confirmChoice", available);
  const failed = step(saving, "trackingSaveFailed");
  assert.deepEqual(failed, { ...row, draft: tag("saveFailed", { remote: "origin" }) });
  assert.deepEqual(step(failed, "confirmChoice", available), saving);
  assert.deepEqual(step(failed, "confirmChoice", remaining), removed);
  assert.deepEqual(step(failed, "refreshDestinations", remaining), removed);
  assert.deepEqual(step(failed, "refreshDestinations", available), failed);
  assert.deepEqual(step(failed, "cancelChoice"), row);
  assert.deepEqual(step(failed, "selectDestination", { ...available, remote: "backup" }), replacement);
  assert.deepEqual(step(row, "trackingSaveFailed"), row);
  assert.deepEqual(step(replacement, "confirmChoice", remaining).draft, tag("requestTracking", { remote: "backup" }));
  assert.deepEqual(step(chosen, "confirmChoice", { remotes: ["origin", "backup"] }).draft, tag("requestTracking", { remote: "origin" }));
  assert.deepEqual(step(row, "confirmChoice", { remotes: ["origin", "backup"] }), row);
  assert.deepEqual(step({ ...ignored, decision: tag("tracked") }, "undoIgnore").decision, tag("tracked"));
}
// A reminder beyond the final signed minute cannot become due.
const lastMinute = (1n << 63n) - 1n;
for (const start of [lastMinute - 59n, lastMinute, lastMinute - 60n, -(1n << 63n)]) {
  for (const instant of [start, lastMinute - 1n, lastMinute]) {
    const decision = tag("found", { foundAt: start });
    assert.deepEqual(bm.dueAt(decision, { instant, localHour: 0n, localMinute: 0 }),
      tag(start + 60n <= instant ? "askNow" : "notYet"));
  }
}
const rates = ["one", "two", "three", "four", "five", "six"];
const delays = ["oneMinute", "twoMinutes", "fiveMinutes"];
const outcomes = ["notYetAttempted", "pushed", "fastForwarded", "upToDate", "rejected", "unreachable", "diverged", "blocked", "needsPull", "needsPush", "remoteGone"];
const directions = ["pushAndPull", "pushOnly", "pullOnly"];
const attempts = ["firstTry", "firstRetry"];
const allAttempts = ["firstTry", "firstRetry", "secondRetry", "thirdRetry"];
const counts = ["oneRetry", "twoRetries", "threeRetries"];
const retriesOptions = [null, ...counts.flatMap((c) => delays.map((d) => [c, d]))];
const retriesValue = (r) => (r === null ? tag("noRetries") : tag("retrying", { count: tag(r[0]), delay: tag(r[1]) }));
const retriesName = (r) => (r === null ? "noRetries" : `retrying(${r[0]},${r[1]})`);
const retriesOf = (v) => (v.$tag === "noRetries" ? null : [v.count.$tag, v.delay.$tag]);
const commitCounts = [0, 1, 2];
const fetches = [
  ["upToDate", tag("upToDate")], ["ahead", tag("ahead")], ["behind", tag("behind")],
  ...commitCounts.flatMap((a) => commitCounts.map((b) => [`diverged(${a},${b})`, tag("diverged", { ahead: a, behind: b })])),
  ["fetchUnreachable", tag("fetchUnreachable")],
];
const divergenceText = (d) => (d.$tag === "notDiverged" ? "notDiverged" : `divergedBy(${d.ahead},${d.behind})`);
const divergenceFor = (outcome) => (outcome === "diverged" ? tag("divergedBy", { ahead: 2, behind: 1 }) : tag("notDiverged"));
const pushes = ["pushed", "nothingToPush", "rejected", "unreachable"];
const forwards = ["fastForwarded", "blockedByLocalChanges"];
const shownOptions = [null, ...outcomes];
const lastSlots = [0, 15, 30, 45, 50];
const hourOffsets = [-1, 0];
const attemptOffsets = [-6, -5, -2, -1, 0, 1];
const minutes = [0, 9, 10, 15, 16, 29, 30, 44, 45, 47, 50, 59];
const hour = 490000n;

const overrideOf = (overridden) =>
  overridden
    ? { pushesPerHour: tag("ownPushesPerHour", { value: tag("four") }), direction: tag("ownDirection", { value: tag("pushOnly") }), retries: tag("ownRetries", { value: retriesValue(["twoRetries", "twoMinutes"]) }) }
    : { pushesPerHour: tag("inheritPushesPerHour"), direction: tag("inheritDirection"), retries: tag("inheritRetries") };
const syncedText = (synced) => synced.map((e) => `${e.path}#${e.branch}:${e.outcome.$tag}`).join(",");
const summaryText = (summary) => `${summary.$tag}[${syncedText(summary.repositories)}]`;
const shownName = (s) => (s === null ? "nothingShown" : `showing(${s})`);
const shownValue = (s) => (s === null ? tag("nothingShown") : tag("showing", { outcome: tag(s) }));

// Compare the generated scheduler with exact addition at the signed clock limit.
for (const [delay, minutes] of [["oneMinute", 1n], ["twoMinutes", 2n], ["fiveMinutes", 5n]]) {
  const retries = retriesValue(["oneRetry", delay]);
  const now = { instant: lastMinute, localHour: hour, localMinute: 5 };
  for (const elapsed of [minutes - 1n, minutes, minutes + 1n]) {
    const state = {
      lastSuccess: tag("noSuccess"), lastAttemptAt: lastMinute - elapsed, lastLocalHour: hour, lastLocalMinute: 0,
      lastSlotStart: 0, lastOutcome: tag("unreachable"), attempt: tag("firstTry"), divergence: tag("notDiverged"),
    };
    assert.deepEqual(bm.decide(state, now, 0, retries), tag(elapsed < minutes ? "wait" : "retrySync"));
  }
}

// The worker supplies its last successful tick, independently of the branch's last sync.
{
  const at = (h, m) => ({ instant: BigInt(h * 60 + m), localHour: BigInt(h), localMinute: m });
  const policy = { pushesPerHour: tag("four"), direction: tag("pushAndPull"), retries: tag("noRetries") };
  const state = { lastSuccess: tag("noSuccess"), lastAttemptAt: 615n, lastLocalHour: 10n, lastLocalMinute: 15, lastSlotStart: 15,
    lastOutcome: tag("pushed"), attempt: tag("firstTry"), divergence: tag("notDiverged") };
  // The missed boundary can be the same local slot as the old future record.
  const future = { ...state, lastSuccess: tag("noSuccess"), lastAttemptAt: 600n, lastLocalMinute: 0, lastSlotStart: 0 };
  assert.deepEqual(bm.scheduledDecision(policy, future, at(10, 1), at(9, 59)), tag("sync"));
  const next = tag("slot", { next: tag("thisHour", { minute: 30 }) });
  for (const [previous, now, expected] of [
    [at(10, 15), at(9, 20), next],
    [at(9, 20), at(9, 20), next],
    [at(9, 20), at(9, 29), next],
    [at(9, 29), at(9, 30), tag("dueNow")],
    [at(9, 20), at(9, 32), tag("dueNow")],
    [at(9, 59), at(10, 0), tag("dueNow")],
    [at(10, 15), { ...at(9, 20), instant: 620n }, tag("dueNow")],
  ]) {
    assert.deepEqual(bm.nextSyncOf(policy, state, now, previous), expected);
    assert.deepEqual(bm.scheduledDecision(policy, state, now, previous),
      tag(expected.$tag === "dueNow" ? "sync" : "wait"));
  }
}

// New dispatch rules sit outside the Lean scheduler. Check every local minute,
// including the last minute before the hour, independently of the parity count.
for (const [index, rate] of rates.entries()) {
  const width = 60 / (index + 1);
  for (let minute = 0; minute < 60; minute++) {
    const now = { instant: hour * 60n + BigInt(minute), localHour: hour, localMinute: minute };
    const plan = tag("reconnecting", { decision: tag("sync") });
    assert.deepEqual(bm.remember(plan, tag(rate), now, tag("unreachable")), tag("ready"));
    const memory = bm.remember(plan, tag(rate), now, tag("upToDate"));
    const until = now.instant + BigInt(width + 1);
    const skip = (minute + 1) % width === 0;
    assert.deepEqual(memory, skip ? tag("covered", { until }) : tag("ready"));
    if (skip) {
      const dispatch = time => bm.planSync(tag("online"), memory, tag("automatic"), tag("sync"), time);
      assert.deepEqual(dispatch(now.instant + 1n), tag("holding", { until }));
      assert.deepEqual(dispatch(until), tag("starting", { decision: tag("sync") }));
      assert.deepEqual(bm.nextWithMemory(memory, tag("dueNow")), tag("scheduledAt", { instant: until }));
    }
  }
}

const lines = [];
for (const rate of rates) for (let minute = 0; minute < 60; minute++) {
  lines.push(`slot ${rate} ${minute} -> ${bm.slotStart(tag(rate), minute)}`);
}
for (const rate of rates) for (const delay of delays) for (const overridden of [false, true])
  for (const lastOutcome of outcomes) for (const attempt of attempts) for (const lastSlot of lastSlots)
    for (const hourOffset of hourOffsets) for (const attemptOffset of attemptOffsets) for (const minute of minutes) {
      const instant = hour * 60n + BigInt(minute);
      const now = { instant, localHour: hour, localMinute: minute };
      const state = {
        lastSuccess: tag("noSuccess"), lastAttemptAt: instant + BigInt(attemptOffset), lastLocalHour: hour + BigInt(hourOffset), lastLocalMinute: minute,
        lastSlotStart: lastSlot, lastOutcome: tag(lastOutcome), attempt: tag(attempt), divergence: divergenceFor(lastOutcome),
      };
      const applied = bm.effectivePolicy({ pushesPerHour: tag(rate), direction: tag("pushAndPull"), retries: retriesValue(["oneRetry", delay]) }, overrideOf(overridden));
      const slot = bm.slotStart(applied.pushesPerHour, minute);
      const decision = bm.decide(state, now, slot, applied.retries);
      lines.push(`decide ${rate} ${delay} ${overridden} ${lastOutcome} ${attempt} ${lastSlot} ${hourOffset} ${attemptOffset} ${minute} -> ${decision.$tag}`);
    }

for (const rate of rates) for (const direction of directions) for (const retries of retriesOptions)
  for (const rateChoice of [null, ...rates]) for (const directionChoice of [null, ...directions])
    for (const retriesChoice of [undefined, ...retriesOptions]) {
    const overrides = {
      pushesPerHour: rateChoice === null ? tag("inheritPushesPerHour") : tag("ownPushesPerHour", { value: tag(rateChoice) }),
      direction: directionChoice === null ? tag("inheritDirection") : tag("ownDirection", { value: tag(directionChoice) }),
      retries: retriesChoice === undefined ? tag("inheritRetries") : tag("ownRetries", { value: retriesValue(retriesChoice) }),
    };
    const applied = bm.effectivePolicy({ pushesPerHour: tag(rate), direction: tag(direction), retries: retriesValue(retries) }, overrides);
    lines.push(`override ${rate} ${direction} ${retriesName(retries)} ${rateChoice ?? "inherit"} ${directionChoice ?? "inherit"} ${retriesChoice === undefined ? "inherit" : retriesName(retriesChoice)} -> ${applied.pushesPerHour.$tag} ${applied.direction.$tag} ${retriesName(retriesOf(applied.retries))}`);
  }

for (const retries of retriesOptions) for (const attempt of allAttempts) for (const lastOutcome of outcomes)
  for (const attemptOffset of attemptOffsets) for (const minute of [16, 20, 29]) {
    const instant = hour * 60n + BigInt(minute);
    const now = { instant, localHour: hour, localMinute: minute };
    const state = {
      lastSuccess: tag("noSuccess"), lastAttemptAt: instant + BigInt(attemptOffset), lastLocalHour: hour, lastLocalMinute: minute,
      lastSlotStart: 15, lastOutcome: tag(lastOutcome), attempt: tag(attempt), divergence: divergenceFor(lastOutcome),
    };
    const decision = bm.decide(state, now, bm.slotStart(tag("four"), minute), retriesValue(retries));
    const go = bm.goFor(decision, tag(attempt));
    const ran = go.$tag === "run" ? go.attempt.$tag : "stay";
    lines.push(`retry ${retriesName(retries)} ${attempt} ${lastOutcome} ${attemptOffset} ${minute} -> ${decision.$tag} ${ran}`);
  }

const firstTryState = { lastSuccess: tag("noSuccess"), lastAttemptAt: hour * 60n, lastLocalHour: hour, lastLocalMinute: 0, lastSlotStart: 0, lastOutcome: tag("pushed"), attempt: tag("firstTry"), divergence: tag("notDiverged") };
const divergedState = { ...firstTryState, lastOutcome: tag("diverged"), divergence: tag("divergedBy", { ahead: 2, behind: 1 }) };
const syncStates = [
  ["firstTry", firstTryState],
  ["diverged", divergedState],
  ...allAttempts.map((a) => [`after-${a}`, { lastSuccess: tag("noSuccess"), lastAttemptAt: hour * 60n + 14n, lastLocalHour: hour, lastLocalMinute: 14, lastSlotStart: 15, lastOutcome: tag("unreachable"), attempt: tag(a), divergence: tag("notDiverged") }]),
];
const now = { instant: hour * 60n + 15n, localHour: hour, localMinute: 15 };
const repository = { path: "/code/app", remote: "origin", overrides: overrideOf(false) };
for (const direction of directions) for (const retries of [null, ...counts.map((c) => [c, "oneMinute"])]) for (const [label, state] of syncStates) for (const [fetchName, fetched] of fetches) for (const pushed of pushes)
  for (const forwarded of forwards) for (const shown of shownOptions) for (const remotePresent of [true, false]) {
    const calls = [];
    const git = {
      local: () => ({ branches: [{ branch: "main", checkedOut: tag("inWorktree") }], remote: tag(remotePresent ? "remotePresent" : "remoteMissing") }),
      fetch: () => (calls.push("fetch"), fetched),
      push: () => (calls.push("push"), tag(pushed)),
      fastForward: () => (calls.push("fastForward"), tag(forwarded)),
    };
    const notifications = {
      current: () => (calls.push("current"), shownValue(shown)),
      clear: () => calls.push("clear"),
      syncFailed: (_p, _r, _b, o) => calls.push(`syncFailed(${o.$tag})`),
      updateFailure: (_p, _r, _b, o) => calls.push(`updateFailure(${o.$tag})`),
      summarize: (summary) => calls.push(`summarize(${summaryText(summary)})`),
    };
    const policy = { pushesPerHour: tag("four"), direction: tag(direction), retries: retriesValue(retries) };
    const [next] = bm.tick(git, notifications, now, { policy, repositories: [{ repository, branches: [{ branch: "main", decision: tag("tracked"), state }] }] }, now, tag("scheduled")).repositories;
    const s = next.branches[0].state;
    lines.push(`sync ${direction} ${retriesName(retries)} ${label} ${fetchName} ${pushed} ${forwarded} ${shownName(shown)} ${remotePresent} -> [${calls.join(",")}] ${s.lastAttemptAt - now.instant} ${s.lastSlotStart} ${s.lastOutcome.$tag} ${s.attempt.$tag} ${divergenceText(s.divergence)}`);
    if (remotePresent) continue;
    calls.length = 0;
    const present = { ...git, local: () => ({ branches: [{ branch: "main", checkedOut: tag("inWorktree") }], remote: tag("remotePresent") }) };
    const [forced] = bm.tick(present, notifications, now, { policy, repositories: [{ repository, branches: [{ branch: "main", decision: tag("tracked"), state }] }] }, now,
      tag("syncNow", { path: "/code/app", branch: "main" })).repositories;
    const f = forced.branches[0].state;
    lines.push(`syncnow ${direction} ${retriesName(retries)} ${label} ${fetchName} ${pushed} ${forwarded} ${shownName(shown)} -> [${calls.filter((c) => !c.startsWith("summarize")).join(",")}] ${f.lastAttemptAt - now.instant} ${f.lastOutcome.$tag} ${f.attempt.$tag} ${divergenceText(f.divergence)}`);
  }

const rateChoiceName = (c) => (c.$tag === "inheritPushesPerHour" ? "inherit" : c.value.$tag);
const retriesChoiceName = (c) => (c.$tag === "inheritRetries" ? "inherit" : retriesName(retriesOf(c.value)));
const directionChoiceName = (c) => (c.$tag === "inheritDirection" ? "inherit" : c.value.$tag);
const repoText = (t) => {
  const r = t.repository;
  const branches = t.branches.map((b) => `${b.branch}:${b.state.lastAttemptAt}:${b.state.lastOutcome.$tag}:${b.state.attempt.$tag}:${divergenceText(b.state.divergence)}`).join("|");
  return `${r.path}:${r.remote}:${rateChoiceName(r.overrides.pushesPerHour)}:${directionChoiceName(r.overrides.direction)}:${retriesChoiceName(r.overrides.retries)}:[${branches}]`;
};
const configText = (c) => `${c.policy.pushesPerHour.$tag} ${c.policy.direction.$tag} ${retriesName(retriesOf(c.policy.retries))} [${c.repositories.map(repoText).join(",")}]`;
const changeText = (r) => (r.$tag === "changed" ? `changed ${configText(r.configuration)}` : "notTracked");
const repoA = {
  repository: { path: "/a", remote: "origin", overrides: { pushesPerHour: tag("ownPushesPerHour", { value: tag("one") }), direction: tag("inheritDirection"), retries: tag("inheritRetries") } },
  branches: [{ branch: "main", decision: tag("tracked"), state: syncStates[0][1] }],
};
const repoB = {
  repository: { path: "/b", remote: "backup", overrides: { pushesPerHour: tag("inheritPushesPerHour"), direction: tag("ownDirection", { value: tag("pullOnly") }), retries: tag("ownRetries", { value: tag("noRetries") }) } },
  branches: [{ branch: "trunk", decision: tag("tracked"), state: { ...syncStates[3][1], lastOutcome: tag("rejected") } }],
};
const repoD = {
  repository: { path: "/d", remote: "origin", overrides: { pushesPerHour: tag("inheritPushesPerHour"), direction: tag("inheritDirection"), retries: tag("inheritRetries") } },
  branches: [{ branch: "main", decision: tag("tracked"), state: divergedState }],
};
const rateChoices = [tag("inheritPushesPerHour"), ...rates.map((r) => tag("ownPushesPerHour", { value: tag(r) }))];
const retriesChoices = [tag("inheritRetries"), ...retriesOptions.map((r) => tag("ownRetries", { value: retriesValue(r) }))];
const management = [];
const branchCases = [];
const discoveryCases = [];
const addCases = [];
const inspections = [
  ["notARepository", tag("notARepository")], ["noRemote", tag("noRemote")],
  ["detached", tag("repository", { head: tag("detached"), remotes: ["origin"] })],
  ["origin", tag("repository", { head: tag("onBranch", { branch: "trunk" }), remotes: ["origin"] })],
  ["originBackup", tag("repository", { head: tag("onBranch", { branch: "trunk" }), remotes: ["origin", "backup"] })],
];
const directionChoices = [tag("inheritDirection"), ...directions.map((d) => tag("ownDirection", { value: tag(d) }))];
for (const [label, repositories] of [["none", []], ["a", [repoA]], ["b", [repoB]], ["ab", [repoA, repoB]], ["ba", [repoB, repoA]]]) {
  const c = { policy: { pushesPerHour: tag("four"), direction: tag("pushAndPull"), retries: retriesValue(["oneRetry", "twoMinutes"]) }, repositories };
  for (const path of ["/a", "/b", "/c"]) {
    for (const [inspectionLabel, inspection] of inspections) {
      const git = { inspect: () => inspection };
      const check = bm.checkRepository(git, c, path);
      addCases.push(`edit ${label} check ${path} ${inspectionLabel} -> ${check.$tag === "problem" ? `problem ${check.problem.$tag}` : `ready [${check.remotes.join(",")}] ${check.branch}`}`);
      for (const remote of ["origin", "backup"]) {
        const added = bm.addRepository(git, c, path, remote);
        addCases.push(`edit ${label} add ${path} ${inspectionLabel} ${remote} -> ${added.$tag === "added" ? `added ${configText(added.configuration)}` : `refused ${added.problem.$tag}`}`);
      }
    }
    management.push(`edit ${label} remove ${path} -> ${changeText(bm.removeRepository(c, path))}`);
    for (const choice of rateChoices) management.push(`edit ${label} rate ${path} ${rateChoiceName(choice)} -> ${changeText(bm.overridePushesPerHour(c, path, choice))}`);
    for (const choice of retriesChoices) management.push(`edit ${label} retries ${path} ${retriesChoiceName(choice)} -> ${changeText(bm.overrideRetries(c, path, choice))}`);
    for (const choice of directionChoices) management.push(`edit ${label} direction ${path} ${directionChoiceName(choice)} -> ${changeText(bm.overrideDirection(c, path, choice))}`);
  }
  for (const rate of rates) management.push(`edit ${label} globalRate ${rate} -> ${configText(bm.setPushesPerHour(c, tag(rate)))}`);
  for (const retries of retriesOptions) management.push(`edit ${label} globalRetries ${retriesName(retries)} -> ${configText(bm.setRetries(c, retriesValue(retries)))}`);
  for (const direction of directions) management.push(`edit ${label} globalDirection ${direction} -> ${configText(bm.setDirection(c, tag(direction)))}`);
}

{
  const lists = [[], ...outcomes.map((a) => [["/a", a]]),
    ...outcomes.flatMap((a) => outcomes.map((b) => [["/a", a], ["/b", b]])),
    ...outcomes.flatMap((a) => outcomes.flatMap((b) => outcomes.map((c) => [["/a", a], ["/b", b], ["/c", c]])))];
  for (const list of lists) {
    const synced = list.map(([path, outcome]) => ({ path, branch: "main", outcome: tag(outcome) }));
    const step = bm.summaryOf(synced);
    const said = step.$tag === "showSummary" ? summaryText(step.summary) : "nothing";
    lines.push(`summary [${syncedText(synced)}] -> ${said}`);
  }
}

{
  const nextText = (n) => (n.$tag === "thisHour" ? `thisHour(${n.minute})` : "nextHour");
  const syncText = (n) => (n.$tag === "dueNow" ? "dueNow" : n.$tag === "retryAt" ? `retryAt(${n.instant - hour * 60n})` : `slot(${nextText(n.next)})`);
  for (const outcome of outcomes) for (const attempt of allAttempts) for (const retries of retriesOptions) {
    const status = bm.statusOf(tag(outcome), tag(attempt), retriesValue(retries));
    lines.push(`status ${outcome} ${attempt} ${retriesName(retries)} -> ${status.$tag} ${bm.toneOf(status).$tag} ${bm.fixFor(status).$tag}`);
  }
  for (const rate of rates) for (let minute = 0; minute < 60; minute++) {
    lines.push(`next ${rate} ${minute} -> ${nextText(bm.nextSlot(tag(rate), minute))}`);
  }
  for (const rate of rates) for (const delay of delays) for (let minute = 0; minute < 60; minute++) {
    lines.push(`order ${rate} ${delay} ${minute} -> ${bm.retryOrder(tag(rate), tag(delay), minute).$tag}`);
  }
  for (const retries of retriesOptions) for (const outcome of outcomes) for (const attempt of allAttempts)
    for (const lastMinute of [15, 16, 20, 27, 28, 29]) for (const minute of [16, 17, 20, 29, 30, 31]) {
      const state = { lastSuccess: tag("noSuccess"), lastAttemptAt: hour * 60n + BigInt(lastMinute), lastLocalHour: hour, lastLocalMinute: lastMinute,
        lastSlotStart: 15, lastOutcome: tag(outcome), attempt: tag(attempt), divergence: divergenceFor(outcome) };
      const now = { instant: hour * 60n + BigInt(minute), localHour: hour, localMinute: minute };
      const policy = { pushesPerHour: tag("four"), direction: tag("pushAndPull"), retries: retriesValue(retries) };
      lines.push(`nextsync ${retriesName(retries)} ${outcome} ${attempt} ${lastMinute} ${minute} -> ${syncText(bm.nextSyncOf(policy, state, now, now))}`);
    }
  for (const [label, repositories] of [["none", []], ["a", [repoA]], ["b", [repoB]], ["ab", [repoA, repoB]], ["ba", [repoB, repoA]], ["d", [repoD]], ["ad", [repoA, repoD]]]) {
    const c = { policy: { pushesPerHour: tag("four"), direction: tag("pushAndPull"), retries: retriesValue(["oneRetry", "twoMinutes"]) }, repositories };
    for (const minute of [0, 17, 50]) for (const permission of ["notAsked", "granted", "denied"]) {
      const sample = { instant: hour * 60n + BigInt(minute), localHour: hour, localMinute: minute };
      const m = bm.menu({ permission: () => tag(permission) }, sample, c, sample);
      if (label === "a") {
        const saved = { ...repoA, branches: repoA.branches.map(b => ({ ...b, decision: tag("leftAlone") })) };
        const stopped = bm.menu({ permission: () => tag(permission) }, sample, { ...c, repositories: [saved] }, sample);
        assert.equal(stopped.state.$tag, "someRepositories");
        assert.deepEqual(stopped.rows, []);
        assert.deepEqual(stopped.newBranches, []);
      }
      const stateText = m.state.$tag === "noRepositories" ? "noRepositories" : `someRepositories(${m.state.tone.$tag})`;
      const rowsText = m.rows.map((r) => `${r.path}#${r.branch}:${r.status.$tag}:${r.tone.$tag}:${syncText(r.next)}:${divergenceText(r.divergence)}`).join(",");
      lines.push(`menu ${label} ${minute} ${permission} -> ${stateText} ${m.notice.$tag} [${rowsText}]`);
    }
  }
}

{
  const fresh = { lastSuccess: tag("noSuccess"), lastAttemptAt: 0n, lastLocalHour: 0n, lastLocalMinute: 0, lastSlotStart: 0, lastOutcome: tag("notYetAttempted"), attempt: tag("firstTry"), divergence: tag("notDiverged") };
  const decisionText = (d) => (d.$tag === "found" ? `found(${d.foundAt - hour * 60n})` : d.$tag);
  const branchesText = (bs) => bs.map((b) => `${b.branch}:${decisionText(b.decision)}`).join(",");
  const decisions = [tag("found", { foundAt: hour * 60n - 60n }), tag("found", { foundAt: hour * 60n - 59n }), tag("asked"), tag("tracked"), tag("leftAlone")];
  const main = { branch: "main", decision: tag("tracked"), state: fresh };
  const knowns = [[main], ...decisions.map((d) => [main, { branch: "feature", decision: d, state: fresh }])];
  const lb = (branch, out) => ({ branch, checkedOut: tag(out ? "inWorktree" : "notCheckedOut") });
  const locals = [[lb("main", true)], [lb("main", true), lb("feature", true)], [lb("main", true), lb("feature", false)],
    [lb("main", true), lb("spike", true), lb("old", false)]];
  const now = { instant: hour * 60n, localHour: hour, localMinute: 0 };
  for (const known of knowns) {
    for (const local of locals) {
      const text = local.map((l) => `${l.branch}:${l.checkedOut.$tag === "inWorktree"}`).join(",");
      discoveryCases.push(`reconcile [${branchesText(known)}] [${text}] -> [${branchesText(bm.reconcile(known, local, now))}]`);
    }
    const repos = [{ repository: { path: "/a", remote: "origin", overrides: { pushesPerHour: tag("inheritPushesPerHour"), direction: tag("inheritDirection"), retries: tag("inheritRetries") } }, branches: known }];
    const c = { onboarding: tag("onboarded"), policy: { pushesPerHour: tag("four"), direction: tag("pushAndPull"), retries: tag("noRetries") }, repositories: repos };
    const asking = bm.dueToAsk(repos, now);
    const due = asking.$tag === "askAbout" ? asking.branches.map((b) => `${b.path}#${b.branch}`).join(",") : "";
    discoveryCases.push(`ask [${branchesText(known)}] -> [${due}] [${bm.markAsked(repos, now).map((t) => branchesText(t.branches)).join(",")}]`);
    if (known[1]?.decision === decisions[0]) {
      const dueBranch = known[1];
      const later = { ...dueBranch, branch: "later", decision: decisions[1] };
      const second = { ...repos[0].repository, path: "/b" };
      const empty = { repository: { ...second, path: "/empty" }, branches: [] };
      const batch = [...repos, empty, { repository: second, branches: [later, dueBranch] }];
      assert.deepEqual(bm.dueToAsk(batch, now).branches, [
        { path: "/a", branch: "feature" }, { path: "/b", branch: "feature" },
      ]);
      const marked = bm.markAsked(batch, now);
      assert.deepEqual(bm.dueToAsk(marked, now), tag("nothingToAsk"));
      assert.deepEqual(bm.dueToAsk(marked, { ...now, instant: now.instant + 1n }).branches,
        [{ path: "/b", branch: "later" }]);
    }
    for (const [inspectionLabel, inspection] of inspections) for (const remote of ["origin", "backup"]) for (const path of ["/a", "/b"]) {
      const notifications = { clear: () => {} };
      const reply = bm.changeRemote({ inspect: () => inspection }, notifications, c, path, remote);
      const text = reply.$tag === "remoteChanged" ? `remoteChanged ${configText(reply.configuration)}`
        : reply.$tag === "remoteRefused" ? `remoteRefused ${reply.problem.$tag}` : "remoteNotTracked";
      management.push(`remote [${branchesText(known)}] ${path} ${inspectionLabel} ${remote} -> ${text}`);
    }
    if (known.length === 1) {
      const previous = { ...main, state: { ...fresh, lastSuccess: tag("noSuccess"), lastAttemptAt: 42n, lastOutcome: tag("unreachable"), attempt: tag("firstRetry") } };
      const ignored = { ...previous, decision: tag("leftAlone") };
      const sibling = { ...main, branch: "other" };
      const row = (...branches) => ({ ...repos[0], branches });
      const unrelated = { ...row(ignored), repository: { ...repos[0].repository, path: "/b" } };
      const input = { ...c, repositories: [row(ignored, sibling, main), unrelated, row(main)] };
      assert.deepEqual(bm.trackBranch(input, "/a", "main"), tag("startTracking", {
        configuration: { ...c, repositories: [row(previous, sibling, main), unrelated, row(main)] },
        request: tag("syncNow", { path: "/a", branch: "main" }),
      }));
      assert.deepEqual(bm.leaveBranchAlone(input, "/a", "main"), tag("stopTracking", {
        configuration: { ...c, repositories: [row(ignored, sibling, { ...main, decision: tag("leftAlone") }),
          unrelated, row({ ...main, decision: tag("leftAlone") })] },
        path: "/a", branch: "main",
      }));
      // The last matching repository controls admission, even if an earlier one has the branch.
      for (const edit of [bm.trackBranch, bm.leaveBranchAlone]) {
        assert.deepEqual(edit({ ...c, repositories: [row(ignored), row(sibling)] }, "/a", "main"), tag("branchMissing"));
        assert.deepEqual(edit(input, "/missing", "main"), tag("branchMissing"));
      }
    }
    for (const branch of ["main", "feature", "nope"]) {
      const target = known.find((row) => row.branch === branch);
      for (const [label, edit, decision] of [
        ["track", bm.trackBranch, "tracked"],
        ["leave", bm.leaveBranchAlone, "leftAlone"],
      ]) {
        const configuration = { ...c, repositories: [{ ...repos[0], branches: known.map((row) =>
          row.branch === branch ? { ...row, decision: tag(decision) } : row) }] };
        const expected = !target ? tag("branchMissing")
          : label === "leave" ? tag("stopTracking", { configuration, path: "/a", branch })
          : target.decision.$tag === "tracked" ? tag("alreadyTracking")
          : tag("startTracking", { configuration, request: tag("syncNow", { path: "/a", branch }) });
        const reply = edit(c, "/a", branch);
        assert.deepEqual(reply, expected);
        // The former Lean grid printed the resulting configuration even for repeat tracking.
        const result = reply.$tag === "branchMissing" ? "notTracked" : `changed ${configText(reply.configuration ?? c)}`;
        branchCases.push(`${label} [${branchesText(known)}] ${branch} -> ${result}`);
      }
    }
  }
}

const syncCount = lines.length;
{
  const onboardingText = (o) => (o.$tag === "onboarded" ? "onboarded" : `at(${o.step.$tag})`);
  const windowText = (w) => (w.$tag === "menuBarOnly" ? "menuBarOnly" : `window(${w.step.$tag})`);
  const first = bm.launch(tag("noConfiguration"));
  const p = first.configuration.policy;
  lines.push(`launch none -> ${onboardingText(first.configuration.onboarding)} ${windowText(first.window)} ${p.pushesPerHour.$tag} ${p.direction.$tag} ${retriesName(retriesOf(p.retries))}`);
  const states = [tag("onboarded"), ...["welcomeStep", "notificationsStep", "loginStep", "repositoryStep"].map((s) => tag("onboardingAt", { step: tag(s) }))];
  for (const state of states) {
    const c = { onboarding: state, policy: { pushesPerHour: tag("four"), direction: tag("pushAndPull"), retries: tag("noRetries") }, repositories: [] };
    lines.push(`launch ${onboardingText(state)} -> ${windowText(bm.launch(tag("storedConfiguration", { configuration: c })).window)}`);
    lines.push(`advance ${onboardingText(state)} -> ${onboardingText(bm.advanceOnboarding(c).onboarding)}`);
    lines.push(`back ${onboardingText(state)} -> ${onboardingText(bm.backOnboarding(c).onboarding)}`);
    for (const [label, inspection] of inspections) {
      const submit = (remote) => tag("submitFolder", { path: "/code/app", remote });
      for (const action of [tag("openDialog"), tag("cancelDialog"), submit("backup"), submit("origin")]) {
        const reply = bm.repositoryDialog({ inspect: () => inspection }, c, action);
        const at = onboardingText(reply.configuration.onboarding);
        const result = reply.$tag === "dialogClosed" ? `closed ${at} ${configText(reply.configuration)}`
          : reply.$tag === "choosingFolder" ? `open ${at}`
          : reply.$tag === "dialogRefused" ? `inline ${reply.problem.$tag} ${reply.path} ${reply.remote} ${at} ${configText(reply.configuration)}`
          : assert.fail(`Unknown dialog result: ${reply.$tag}`);
        lines.push(`dialog ${onboardingText(state)} ${label} -> ${result}`);
      }
    }
  }
  for (const p of ["notAsked", "granted", "denied"]) {
    for (const l of ["loginEnabled", "loginDisabled", "needsApproval"]) {
      const access = bm.refreshOnboarding({ permission: () => tag(p) }, { status: () => tag(l) });
      lines.push(`refresh ${access.permission.$tag} ${access.login.$tag}`);
    }
  }
}

// The sync fixture preserves every original input label and expected result.
// Require the complete grid even if both the fixture and generator shrink.
const sync = gunzipSync(readFileSync(join(root, "compare/sync.expected.gz")))
  .toString("utf8").trimEnd().split("\n");
assert.equal(sync.length, 922_775, "incomplete sync baseline");
// Keep the comparisons separate so a missing line cannot shift the boundary.
const onboarding = readFileSync(join(root, "compare/onboarding.expected"), "utf8")
  .trimEnd().split("\n");

function compare(label, expected, actual) {
  let differences = 0;
  const count = Math.max(expected.length, actual.length);
  for (let i = 0; i < count; i++) {
    if (expected[i] !== actual[i]) {
      if (differences < 20) console.error(`✗ ${label} line ${i+1}: ${expected[i]}\n  Buttermilk: ${actual[i]}`);
      differences++;
    }
  }
  if (differences > 0) {
    console.error(`${differences} of ${count} cases differ`);
    process.exitCode = 1;
  } else {
    console.log(`${label} agrees with the generated TypeScript on all ${count} cases`);
  }
}

compare("Sync baseline", sync, lines.slice(0, syncCount));
compare("Onboarding baseline", onboarding, lines.slice(syncCount));
const addBaseline = readFileSync(join(root, "compare/add-repository.expected"), "utf8")
  .trimEnd().split("\n");
compare("Add Repository baseline", addBaseline, addCases);
const managementBaseline = readFileSync(join(root, "compare/management.expected"), "utf8")
  .trimEnd().split("\n");
compare("Repository management baseline", managementBaseline, management);
const branchBaseline = readFileSync(join(root, "compare/branches.expected"), "utf8")
  .trimEnd().split("\n");
compare("Branch edit baseline", branchBaseline, branchCases);
const discoveryBaseline = readFileSync(join(root, "compare/discovery.expected"), "utf8")
  .trimEnd().split("\n");
compare("Discovery and reminder baseline", discoveryBaseline, discoveryCases);
