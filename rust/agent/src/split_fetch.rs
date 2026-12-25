//! Read the exact source and publication tips before asking Buttermilk which transfer is safe.
use super::GitImpl;
use crate::sync_work::Key;
use dispatch::{CommitCount, EndpointHistory, FetchOutcome, PeriodRoute, SourcePosition, split_fetch};

impl GitImpl {
    pub(super) fn compare_tips(&self, dir: &str, left: &str, right: &str) -> FetchOutcome {
        let out = self.run(dir, &["--no-replace-objects", "rev-list", "--left-right", "--count", &format!("{left}...{right}"), "--"]);
        if !out.ok { return FetchOutcome::FetchUnreachable; }
        let counts: Vec<_> = out.stdout.split_whitespace().map(str::parse::<i32>).collect();
        match counts.as_slice() {
            [Ok(0), Ok(0)] => FetchOutcome::UpToDate,
            [Ok(_), Ok(0)] => FetchOutcome::Ahead,
            [Ok(0), Ok(n)] if *n > 0 => FetchOutcome::Incoming { count: CommitCount(*n) },
            [Ok(a), Ok(b)] => FetchOutcome::Diverged { ahead: CommitCount(*a), behind: CommitCount(*b) },
            _ => FetchOutcome::FetchUnreachable,
        }
    }

    pub(super) fn inspect_split(&mut self, key: &Key, route: &PeriodRoute) -> FetchOutcome {
        use FetchOutcome::*;
        let dir = &key.0.0;
        let pull = &route.pull.remote;
        let push = &route.push.remote;
        let source_ref = format!("refs/heads/{}", route.pull.branch.0);
        if !self.remotes(dir).is_some_and(|names| names.contains(&pull.0))
            || !self.run(dir, &["check-ref-format", &source_ref]).ok {
            return PullReview;
        }
        for remote in [pull, push] {
            if !self.run_network(dir, remote, &["fetch", "--quiet", "--no-tags", "--", &remote.0]).is_some_and(|r| r.ok) {
                return FetchUnreachable;
            }
        }
        let Some(advertised) = self.run_network(dir, pull, &["ls-remote", "--refs", "--", &pull.0, &source_ref])
            .filter(|r| r.ok) else { return FetchUnreachable };
        if advertised.stdout.is_empty() {
            return split_fetch(EndpointHistory::Compatible, SourcePosition::NoSource, UpToDate);
        }
        let Some((source, name)) = advertised.stdout.trim_end_matches('\n').split_once('\t') else { return FetchUnreachable };
        if name != source_ref || !matches!(source.len(), 40 | 64) || !source.bytes().all(|b| b.is_ascii_hexdigit()) {
            return FetchUnreachable;
        }
        // inspect_branch records the exact push lease and applies deletion consent.
        let result = self.inspect_branch(key, push);
        if let Some(action) = result {
            if action != Ahead { return action; }
        }
        let Some(local) = self.inspected_local(key) else { return FetchUnreachable };
        let position = match self.compare_tips(dir, local, source) {
            Ahead => SourcePosition::SourceOlder,
            Incoming { count } => SourcePosition::SourceNewer { count },
            UpToDate => SourcePosition::SourceCurrent,
            Diverged { .. } => SourcePosition::SourceConflict,
            _ => return FetchUnreachable,
        };
        let (history, target) = match self.advertised_tip(key) {
            None => (EndpointHistory::Compatible, Ahead),
            Some(target) => {
                let history = match self.compare_tips(dir, source, target) {
                    Diverged { .. } => EndpointHistory::Independent,
                    FetchUnreachable => EndpointHistory::Unreadable,
                    _ => EndpointHistory::Compatible,
                };
                (history, self.compare_tips(dir, local, target))
            }
        };
        self.record_review(key, history.clone());
        let decision = split_fetch(history, position, target);
        if matches!(decision, PullReview | PushReview | FetchUnreachable) { return decision; }
        if let Some(recovered) = self.recovery(key, push) {
            match recovered {
                PushReceived if matches!(decision, Incoming { .. }) => {
                    // Only the independently verified pull source may advance the branch.
                    self.select_source(key, source);
                    return PushReceived;
                }
                PushReceived => return PushReview,
                Ahead if decision == Ahead => {}
                Ahead => return PushReview,
                other => return other,
            }
        }
        // A pull uses the source observation. Never turn its tip into a push lease.
        if matches!(decision, Behind | Incoming { .. }) || self.has_pull(key) {
            self.select_source(key, source);
            if let Some(recovered) = self.pull_recovery(key, pull) { return recovered; }
        }
        decision
    }
}
