// Written by buttermilk-rust from dispatch.bm, once: yours from now on.
// Call dispatch::update_branch_evidence (dispatch.bm, line 5044) from your platform: turn what comes in into its parameters, and what it returns into what goes out.

use crate::sync_work::{Key, Work};
use dispatch::{BranchDecision, BranchEvidence, CommitId, ObservedCommit, RepositoryEvidence, SyncOutcome};

pub(crate) fn valid_commit(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()) && value.bytes().any(|b| b != b'0')
}

impl Work {
    // Run the model on just this branch's slot. A separate slot per key
    // avoids scanning the whole repository on every successful transfer.
    pub(crate) fn record_commit(&mut self, key: &Key, outcome: SyncOutcome, value: &str) {
        if !valid_commit(value) { return; }
        let prior = self.commits.get(key).map(|id| BranchEvidence { branch: key.1.clone(), id: id.clone() });
        let next = dispatch::update_branch_evidence(
            RepositoryEvidence(prior.into_iter().collect()), key.1.clone(), BranchDecision::Tracked,
            outcome, ObservedCommit::ObservedCommit { id: CommitId(value.to_owned()) },
        );
        if let Some(row) = next.0.into_iter().next() {
            self.commits.insert(key.clone(), row.id);
        }
    }
}
