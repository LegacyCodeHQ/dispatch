//! Session-only transport evidence. Never persist Git diagnostics or credentials.
use super::GitImpl;
use crate::sync_work::Work;
use dispatch::*;
use std::process::Command;

#[derive(Clone, Debug)]
pub struct AccessIssue {
    pub write: bool,
    pub cause: AccessCause,
    pub affected: BranchAccessList,
    pub remote: Remote,
    pub path: RepositoryPath,
    pub scope: Option<CredentialScope>,
}

impl AccessIssue {
    pub fn remote_for(&self, row: &BranchAccess) -> Remote {
        if row.path == self.path && (row.pull_remote == self.remote || row.push_remote == self.remote) {
            return self.remote.clone();
        }
        if let Some(scope) = &self.scope {
            if row.direction != Direction::PullOnly
                && endpoint_access(row.push.clone(), scope.clone()) == AccessImpact::PauseForAccess
            {
                return row.push_remote.clone();
            }
        }
        row.pull_remote.clone()
    }
}

#[derive(Clone)]
struct Failure {
    path: RepositoryPath,
    remote: Remote,
    write: bool,
    cause: AccessCause,
    endpoint: Option<RemoteEndpoint>,
    fresh: bool,
}

pub(super) struct AccessLedger {
    pub(super) rows: BranchAccessList,
    failures: Vec<Failure>,
}

impl Default for AccessLedger {
    fn default() -> Self {
        Self { rows: BranchAccessList(vec![]), failures: Vec::new() }
    }
}

impl AccessLedger {
    pub(super) fn observe(
        &mut self,
        dir: &str,
        remote: &Remote,
        write: bool,
        ok: bool,
        cause: Option<AccessCause>,
        endpoint: Option<RemoteEndpoint>,
    ) {
        if !ok && cause.is_none() {
            return;
        }
        self.failures.retain(|f| f.path.0 != dir || f.remote != *remote || f.write != write);
        if let Some(cause) = cause {
            self.failures.push(Failure {
                path: RepositoryPath(dir.into()),
                remote: remote.clone(),
                write,
                cause,
                endpoint,
                fresh: true,
            });
        }
    }

    fn issue(&self, f: &Failure) -> Option<AccessIssue> {
        let rows = self.rows.clone();
        let direct = permission_affected_branches(rows.clone(), f.path.clone(), f.remote.clone());
        if direct.0.is_empty() {
            return None;
        }
        let scope = if f.cause == AccessCause::DeniedRemote {
            None
        } else {
            direct.0.iter().find_map(|row| {
                let endpoint = if row.push_remote == f.remote { &row.push } else { &row.pull };
                match endpoint {
                    EndpointAccess::Identified { scope } => Some(scope.clone()),
                    EndpointAccess::Unidentified => None,
                }
            })
        };
        let affected = match &scope {
            Some(id) => affected_branches(rows, id.clone()),
            None => direct,
        };
        Some(AccessIssue {
            write: f.write,
            cause: f.cause.clone(),
            affected,
            path: f.path.clone(),
            remote: f.remote.clone(),
            scope,
        })
    }

    pub(super) fn issues(&self) -> Vec<AccessIssue> {
        self.failures.iter().filter_map(|f| self.issue(f)).collect()
    }

    // Suppress duplicate transfers in this batch. A later scheduled attempt can
    // recheck access through normal Git preflight, without changing the retry budget.
    pub(super) fn blocked(&self, path: &RepositoryPath, branch: &Branch) -> bool {
        self.failures.iter().filter(|f| f.fresh).filter_map(|f| self.issue(f)).any(|issue| {
            branch_affected(issue.affected, path.clone(), branch.clone()) == AccessImpact::PauseForAccess
        })
    }
}

impl GitImpl {
    fn retire_changed_access(&mut self) {
        let mut observed = std::collections::HashMap::new();
        let mut retired_writes = Vec::new();
        self.access.borrow_mut().failures.retain(|failure| {
            let path = &failure.path;
            let remote = &failure.remote;
            let live = observed.entry((path.clone(), remote.clone()))
                .or_insert_with(|| self.remote_endpoint(&path.0, remote));
            match (&failure.endpoint, live.as_ref()) {
                (Some(failed_at), Some(current))
                    if remote_endpoint_relation(failed_at.clone(), current.clone()) == RouteComparison::ChangedRoute => {}
                _ => return true,
            }
            crate::platform_log::record("access.evidence result=retired_changed_address");
            if failure.write {
                retired_writes.push((path.clone(), remote.clone()));
            }
            false
        });
        for endpoint in retired_writes {
            self.failed_push.remove(&endpoint);
        }
    }

    pub(crate) fn access_issues(&mut self, config: &Configuration) -> Vec<AccessIssue> {
        self.retire_changed_access();
        let mut issues = self.access.borrow().issues();
        // A settings edit can publish without running a new Git batch.
        issues.retain_mut(|issue| {
            let live = |path: &RepositoryPath, name: &Branch| {
                config.repositories.0.iter().any(|r| {
                    r.repository.path == *path
                        && r.branches.0.iter().any(|b| b.branch == *name && b.decision == BranchDecision::Tracked)
                })
            };
            issue.affected.0.retain(|r| live(&r.path, &r.branch));
            issue.affected.0.iter().any(|r| r.path == issue.path)
        });
        issues
    }

    pub(crate) fn begin_access(&mut self, config: &Configuration, work: &Work) {
        self.retire_changed_access();
        // Only accept explicit, user-owned bindings. Repository-local Git
        // config, remote URLs and account names cannot link unrelated projects.
        let bindings: Vec<(String, String, String)> = Command::new(&self.git)
            .args(["config", "--global", "--null", "--get-all", "dispatch.credentialBinding"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .into_iter()
            .flat_map(|o| {
                o.stdout.split(|b| *b == 0).filter_map(|v| serde_json::from_slice(v).ok()).collect::<Vec<_>>()
            })
            .collect();
        let ledger = self.access.get_mut();
        ledger.rows.0.clear();
        for repo in &config.repositories.0 {
            let path = &repo.repository.path;
            let direction = effective_policy(config.policy.clone(), repo.repository.overrides.clone()).direction;
            let identity = |remote: &Remote| {
                let mut found = bindings.iter().filter(|(p, r, _)| p == &path.0 && r == &remote.0);
                match (found.next(), found.next()) {
                    (Some((_, _, id)), None) if !id.trim().is_empty() => {
                        EndpointAccess::Identified { scope: CredentialScope(id.clone()) }
                    }
                    _ => EndpointAccess::Unidentified,
                }
            };
            for b in &repo.branches.0 {
                let key = (path.clone(), b.branch.clone());
                let default = work.destinations.get(&key).unwrap_or(&repo.repository.remote);
                let (pull, push) =
                    work.routes.get(&key).map_or((default, default), |r| (&r.pull.remote, &r.push.remote));
                ledger.rows.0.push(BranchAccess {
                    path: path.clone(),
                    branch: b.branch.clone(),
                    decision: b.decision.clone(),
                    direction: direction.clone(),
                    pull_remote: pull.clone(),
                    push_remote: push.clone(),
                    pull: identity(pull),
                    push: identity(push),
                });
            }
        }
        ledger.failures.retain_mut(|f| {
            f.fresh = false;
            ledger.rows.0.iter().any(|r| {
                r.path == f.path
                    && r.decision == BranchDecision::Tracked
                    && (r.pull_remote == f.remote || r.push_remote == f.remote)
            })
        });
    }
}
