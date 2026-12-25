//! Durable scheduling state belongs to a working folder and branch, not a remote
//! name or the whole worker. All retry and scheduling decisions come from
//! the generated model.
use std::collections::HashMap;
use dispatch::*;

pub type Key = (RepositoryPath, Branch);
pub type Activity = HashMap<Key, SyncPhase>;

#[derive(Clone)]
pub(crate) struct PushIntent {
    pub remote: Remote,
    pub destination: String,
    pub commit: String,
    pub creating: bool,
    pub interrupted: bool,
    pub plan: SyncPlan,
}

#[derive(Clone)]
pub(crate) struct PullIntent {
    pub remote: Remote,
    pub destination: String,
    pub base: String,
    pub target: String,
    pub checkout: Option<String>,
    pub plan: SyncPlan,
    pub interrupted: bool,
}

#[derive(Default, Clone)]
pub struct Work {
    pub(crate) paused: std::collections::HashSet<RepositoryPath>,
    pub(crate) missing_local: std::collections::HashSet<Key>,
    pub(crate) commits: HashMap<Key, CommitId>,
    pub(crate) approved: HashMap<(RepositoryPath, Remote), (AddressKey, Option<String>)>,
    pub(crate) notification_periods: HashMap<Key, String>,
    pub(crate) reviews: std::collections::HashSet<Key>,
    pub(crate) routes: HashMap<Key, PeriodRoute>,
    pub(crate) destinations: HashMap<Key, Remote>,
    // Ordered by closure, never keyed by remote: A -> B -> A is three periods.
    pub(crate) periods: HashMap<Key, Vec<ClosedPeriod>>,
    pub(crate) history: HashMap<Key, RemoteHistory>,
    pub(crate) pulls: HashMap<Key, PullIntent>,
    pub(crate) pushes: HashMap<Key, PushIntent>,
    pub(crate) memory: HashMap<Key, SyncMemory>,
    pub activity: Activity,
}

pub struct Batch {
    pub(crate) plans: HashMap<Key, (SyncPlan, PushesPerHour)>,
    pub request: Request,
}

// Opaque identity only. Neither branch tips nor wall-clock slots identify a tracking period.
pub(crate) fn fresh_period() -> String {
    use std::hash::{BuildHasher, RandomState};
    let seed = RandomState::new();
    format!("{:016x}{:016x}", seed.hash_one(0u8), seed.hash_one(1u8))
}

impl Work {
    pub(crate) fn reconcile_periods(&mut self, config: &Configuration) {
        self.paused.retain(|path| config.repositories.0.iter().any(|r| &r.repository.path == path));
        self.approved.retain(|(path, _), _| config.repositories.0.iter().any(|repo| repo.repository.path == *path));
        let mut previous = std::mem::take(&mut self.notification_periods);
        for repo in &config.repositories.0 {
            for row in &repo.branches.0 {
                if row.decision != BranchDecision::Tracked { continue; }
                let key = (repo.repository.path.clone(), row.branch.clone());
                let id = previous.remove(&key).unwrap_or_else(fresh_period);
                self.notification_periods.insert(key, id);
            }
        }
        self.missing_local.retain(|key| self.notification_periods.contains_key(key));
        self.commits.retain(|key, _| self.notification_periods.contains_key(key));
    }

    pub fn refresh_history(&mut self, config: &Configuration, activity: &mut Activity) {
        let mut live = std::collections::HashSet::new();
        for tracked in &config.repositories.0 {
            let repo = &tracked.repository;
            let direction = effective_policy(config.policy.clone(), repo.overrides.clone()).direction;
            for row in &tracked.branches.0 {
                let key = (repo.path.clone(), row.branch.clone());
                live.insert(key.clone());
                if row.decision != BranchDecision::Tracked { continue; }
                if let Some(history) = self.history.get(&key) {
                    let phase = activity.get(&key).cloned().unwrap_or(SyncPhase::Idle);
                    activity.insert(key, remote_phase(history.clone(), direction.clone(), phase));
                }
            }
        }
        self.history.retain(|key, _| live.contains(key));
        self.reviews.retain(|key| live.contains(key));
        self.routes.retain(|key, _| live.contains(key));
        self.destinations.retain(|key, _| live.contains(key));
        self.periods.retain(|key, _| live.contains(key));
    }

    pub fn prepare(&self, git: &crate::GitImpl, config: &Configuration, previous: &Now, now: &Now, network: &Network, previous_network: &Network, request: &Request) -> Batch {
        let mut plans = HashMap::new();
        let mut items = Vec::new();
        for tracked in &config.repositories.0 {
            let repo = &tracked.repository;
            let policy = effective_policy(config.policy.clone(), repo.overrides.clone());
            for row in &tracked.branches.0 {
                if row.decision != BranchDecision::Tracked { continue; }
                let key = (repo.path.clone(), row.branch.clone());
                if self.missing_local.contains(&key) { continue; }
                let remote = self.destinations.get(&key).unwrap_or(&repo.remote);
                let memory = self.memory.get(&key).cloned().unwrap_or(SyncMemory::Ready);
                let trigger = trigger_for(request.clone(), key.0.clone(), key.1.clone());
                let origin = dispatch_trigger(trigger.clone(), memory.clone());
                let due = scheduled_decision(policy.clone(), row.state.clone(), now.clone(), previous.clone());
                let plan = match self.pushes.get(&key).filter(|i| i.interrupted && &i.remote == remote) {
                    Some(intent) => resume_push(network.clone(), intent.plan.clone()),
                    None => plan_sync(network.clone(), memory, trigger.clone(), due, now.instant.clone()),
                };
                let source = self.routes.get(&key).map_or(remote, |r| &r.pull.remote);
                let plan = match self.pulls.get(&key).filter(|i| &i.remote == source) {
                    Some(intent) => {
                        let original = if intent.interrupted { intent.plan.clone() } else { plan };
                        resume_pull(git.pull_tree(&key, intent), network.clone(), original)
                    }
                    None => plan,
                };
                let history = self.history.get(&key).cloned().unwrap_or(RemoteHistory::UnseenRemote);
                let plan = if matches!(history, RemoteHistory::AwaitingChoice | RemoteHistory::VerificationPending) {
                    // The paused fetch path is inspection-only, never a transfer.
                    restoration_check(network.clone(), previous_network.clone(), policy.pushes_per_hour.clone(), previous.clone(), now.clone())
                } else {
                    remote_plan(history, plan)
                };
                let review = if self.reviews.contains(&key) { RouteReview::ReviewRequired } else { RouteReview::ClearRoute };
                let plan = review_plan(review, trigger, plan);
                let mode = if self.paused.contains(&repo.path) { RepositoryMode::SyncPaused } else { RepositoryMode::SyncActive };
                let plan = repository_plan(mode, origin.clone(), plan);
                let decision = dispatch_decision(plan.clone());
                if decision != Decision::Wait {
                    items.push(Dispatch { trigger: origin, path: key.0.clone(), branch: key.1.clone(), remote: remote.clone(), decision });
                }
                plans.insert(key, (plan, policy.pushes_per_hour.clone()));
            }
        }
        Batch { plans, request: Request::Prepared { items: Dispatches(items) } }
    }

    pub fn retain_tracked(&mut self, menu: &mut Menu) {
        let mut live = std::collections::HashSet::new();
        for row in &mut menu.rows.0 {
            let key = (row.path.clone(), row.branch.clone());
            if let Some(memory) = self.memory.get(&key) {
                row.next = next_with_memory(memory.clone(), row.next.clone());
            }
            live.insert(key);
        }
        self.pulls.retain(|key, _| live.contains(key));
        self.pushes.retain(|key, _| live.contains(key));
        self.memory.retain(|key, _| live.contains(key));
        self.activity.retain(|key, _| live.contains(key));
    }
}

impl Batch {
    pub fn activity(&self) -> Activity {
        self.plans.iter().map(|(k, (p, _))| (k.clone(), phase_for(p.clone()))).collect()
    }

    pub fn finish(self, config: &Configuration, now: &Now) -> Work {
        let mut work = Work::default();
        for tracked in &config.repositories.0 {
            for row in &tracked.branches.0 {
                if row.decision != BranchDecision::Tracked { continue; }
                let key = (tracked.repository.path.clone(), row.branch.clone());
                let Some((plan, rate)) = self.plans.get(&key) else { continue };
                let memory = remember(plan.clone(), rate.clone(), now.clone(), row.state.last_outcome.clone());
                if memory != SyncMemory::Ready { work.memory.insert(key.clone(), memory); }
                let phase = completed_phase(phase_for(plan.clone()));
                work.activity.insert(key, phase);
            }
        }
        work
    }
}
