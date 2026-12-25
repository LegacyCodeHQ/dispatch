//! Local-only relocation inspection. A dangling object, reflog or tag
//! alone cannot establish continuity with a live branch.
use super::GitImpl;
use dispatch::{CommitId, ReachableCommits, RepositoryEvidence, RepositoryPath};
use std::collections::HashSet;

impl GitImpl {
    pub(crate) fn reachable_evidence(
        &self,
        candidate: &RepositoryPath,
        saved: &RepositoryEvidence,
    ) -> ReachableCommits {
        let mut checked = HashSet::new();
        for row in &saved.0 {
            let id = &row.id.0;
            if !crate::update_branch_evidence::valid_commit(id) || !checked.insert(id) {
                continue;
            }
            let Ok(output) = self
                .command(
                    &candidate.0,
                    &[
                        "--no-replace-objects",
                        "for-each-ref",
                        "--count=1",
                        "--format=%(refname)",
                        "--contains",
                        id,
                        "refs/heads/",
                        "refs/remotes/",
                    ],
                )
                .env("GIT_NO_LAZY_FETCH", "1")
                .output()
            else {
                continue;
            };
            if output.status.success() && output.stderr.is_empty() && !output.stdout.is_empty() {
                return ReachableCommits(vec![CommitId(id.clone())]);
            }
        }
        ReachableCommits(Vec::new())
    }
}
