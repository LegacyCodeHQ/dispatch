// Expand symbolic cases for the actual tick loops. Every $ variable is
// arbitrary. The same variable in an enclosing scope retains its value.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const record = (...fields) => ["", ...fields];
const given = (fn, args, result) => ["given", fn, args, result];
const notify = (op, ...args) => ["Notifications", op, args];
const config = repos => record("onboarding", "$onboarding", "policy", "$policy", "repositories", repos);
const repo = record("path", "$path", "remote", "$remote", "overrides", "$overrides");
const group = branches => record("repository", repo, "branches", branches);
const applied = record("pushesPerHour", "$rate", "direction", "$dir", "retries", "$retries");
const now = record("instant", "$instant", "localHour", "$hour", "localMinute", "$minute");
const cycle = (repos, synced) => record("repositories", repos, "synced", synced);
const batch = (branches, synced) => record("branches", branches, "synced", synced);
const branch = state => record("branch", "$name", "decision", "$choice", "state", state);
const history = record("lastSuccess", "$priorSuccess", "lastAttemptAt", "$time", "lastLocalHour", "$h", "lastLocalMinute", "$m",
  "lastSlotStart", "$start", "lastOutcome", "$prior", "attempt", "$attempt", "divergence", "$oldCounts");
const old = branch(history);
const before = batch("$prefix", "$priorSyncs");
const go = value => [
  given("scheduledDecision", [applied, history, now, "$previous"], "$scheduled"),
  given("requested", ["$request", "$path", "$name", "$scheduled"], "$wanted"),
  given("syncs", ["$choice", "$wanted"], "$decision"),
  given("goFor", ["$decision", "$attempt"], value),
];

function branchCases(presence, alternate = false) {
  const remote = alternate ? "$chosen" : "$remote";
  const git = op => ["Git", op, ["$path", remote, "$name"]];
  const scan = ["Git", "local", ["$path", remote]];
  const routing = [
    given("remoteFor", ["$request", "$path", "$name", "$remote"], remote),
    given("compareRemotes", ["$remote", remote], alternate ? "changedRoute" : "unchangedRoute"),
  ];
  if (alternate) routing.push(["answer", ...scan, record("branches", "$otherBranches", "remote", presence)]);
  const present = presence === "remotePresent";
  const cases = alternate ? [] : [[old, before, batch("$extended", "$priorSyncs"), [],
    ...go("stay"), ["append", "$prefix", old, "$extended"]]];
  if (presence === "localUnavailable") {
    cases.push([old, before, batch("$extended", "$priorSyncs"), alternate ? [scan] : [],
      ...routing, ...go(["run", "attempt", "$newAttempt"]), ["append", "$prefix", old, "$extended"]]);
    return cases;
  }
  for (const step of present ? ["finished", "pushStep", "fastForwardStep", "recoveredAdvance", "acknowledgeTransfer", "pauseBranch"] : ["missing"]) {
    const acknowledged = step === "acknowledgeTransfer";
    const recovered = step === "recoveredAdvance";
    const outcome = recovered ? "fastForwarded" : acknowledged ? "upToDate" : present ? "$outcome" : "remoteGone";
    const counts = ["finished", "fastForwardStep"].includes(step) ? "$counts" : "notDiverged";
    const next = branch(record("lastSuccess", "$updatedSuccess", "lastAttemptAt", "$instant", "lastLocalHour", "$hour",
      "lastLocalMinute", "$minute", "lastSlotStart", "$slot", "lastOutcome", outcome,
      "attempt", "$newAttempt", "divergence", counts));
    const calls = alternate ? [scan] : [];
    const facts = go(["run", "attempt", "$newAttempt"]);
    facts.push(...routing);
    facts.push(given("sourceFor", ["$request", "$path", "$name"], "$trigger"));
    facts.push(given("successAfter", ["$priorSuccess", "$instant", outcome, "$trigger"], "$updatedSuccess"));
    if (present) {
      calls.push(git("fetch"));
      const action = recovered ? "fastForwardStep" : step === "finished" ? [step, "outcome", outcome] : step;
      facts.push(["answer", ...git("fetch"), "$fetched"],
        given("stepFor", ["$fetched", "$dir"], action));
      if (step === "pauseBranch") {
        cases.push([old, before, batch("$extended", "$priorSyncs"), calls, ...facts,
          ["append", "$prefix", old, "$extended"]]);
        continue;
      }
      if (recovered) {
        calls.push(git("fastForward"));
        facts.push(["answer", ...git("fastForward"), "$reply"],
          given("afterForward", ["$fetched", "$reply"], "recoveredAdvance"));
      }
      if (acknowledged || recovered) {
        // Record the outcome and clear by identity without consulting
        // process-local notification state or adding a summary row.
        cases.push([old, before, batch("$extended", "$priorSyncs"),
          [...calls, notify("clear", "$path", "$name")], ...facts,
          ["append", "$prefix", next, "$extended"]]);
        continue;
      }
      if (step === "finished") {
        facts.push(given("divergenceOf", ["$fetched"], counts));
      } else {
        const push = step === "pushStep";
        const call = git(push ? "push" : "fastForward");
        calls.push(call);
        const convert = push ? "fromPush" : "afterForward";
        facts.push(["answer", ...call, "$reply"]);
        const args = push ? ["$reply"] : ["$fetched", "$reply"];
        cases.push([old, before, batch("$extended", "$priorSyncs"), [...calls], ...facts,
          given(convert, args, "skippedScan"), ["append", "$prefix", old, "$extended"]]);
        facts.push(given(convert, args, ["completed", "outcome", outcome, "divergence", counts]));
      }
    }
    const current = notify("current", "$path", "$name");
    calls.push(current);
    facts.push(["answer", ...current, "$shown"]);
    const synced = record("path", "$path", "branch", "$name", "outcome", outcome);
    for (const [decision, ...effects] of [
      ["leaveAlone"], ["clearShown", notify("clear", "$path", "$name")],
      ["showNew", notify("syncFailed", "$path", remote, "$name", outcome)],
      ["updateShown", notify("updateFailure", "$path", remote, "$name", outcome)],
    ]) {
      cases.push([old, before, batch("$extended", "$more"), [...calls, ...effects], ...facts,
        given("notificationStep", ["$shown", outcome, "$newAttempt", "$retries"], decision),
        ["append", "$prefix", next, "$extended"], ["append", "$priorSyncs", synced, "$more"]]);
    }
  }
  return cases;
}

const groups = [];
const loops = [["cycle", "$repos", cycle([], []), cycle("$kept", "$synced"), groups]];
for (const presence of ["remoteMissing", "remotePresent", "localUnavailable"]) {
  const known = presence === "localUnavailable" ? "$branches" : "$known";
  const carried = "$carried_" + presence;
  const local = ["Git", "local", ["$path", "$remote"]];
  groups.push([group("$branches"), cycle("$priorRepos", carried), cycle("$moreRepos", "$after"),
    [local, "branchCycle"], ["answer", ...local, record("branches", "$local", "remote", presence)],
    given("effectivePolicy", ["$policy", "$overrides"], applied),
    given("slotStart", ["$rate", "$minute"], "$slot"),
    ...(presence === "localUnavailable" ? [] : [given("reconcile", ["$branches", "$local", now], known)]),
    ["append", "$priorRepos", group("$updated"), "$moreRepos"]]);
  loops.push(["branchCycle", known, batch([], carried), batch("$updated", "$after"),
    [...branchCases(presence), ...branchCases("remotePresent", true),
      ...branchCases("remoteMissing", true), ...branchCases("localUnavailable", true)]]);
}

const checks = [
  ["shape", "RemotePresence", "remotePresent|remoteMissing|localUnavailable"],
  ["shape", "Go", "run(attempt:Attempt)|stay"],
];
for (const summary of ["showNothing", ["showSummary", "summary", "$summary"]]) {
  for (const asking of ["nothingToAsk", ["askAbout", "branches", "$questions"]]) {
    const events = ["cycle"];
    if (Array.isArray(summary)) events.push(notify("summarize", "$summary"));
    if (Array.isArray(asking)) events.push(notify("askAboutBranches", "$questions"));
    checks.push(["folds", "tick", ["$previous", config("$repos"), now, "$request"],
      config("$marked"), events, loops,
      given("markAsked", ["$kept", now], "$marked"),
      given("summaryOf", ["$synced"], summary), given("dueToAsk", ["$kept", now], asking)]);
  }
}

const dir = mkdtempSync(join(tmpdir(), "tick-equations-"));
try {
  const file = join(dir, "tick.json");
  writeFileSync(file, JSON.stringify(checks));
  execFileSync(join(process.argv[2], "lean/.lake/build/bin/buttermilk-model"),
    ["--equations", "dispatch.bm", file], { stdio: "inherit" });
} finally {
  rmSync(dir, { recursive: true });
}
