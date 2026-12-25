//! Apply the model's period transitions to the worker's durable state.
//! A missing override uses the original remote for legacy configurations.
use crate::sync_work::Work;
use dispatch::{Branch, Endpoint, PeriodChange, PeriodRoute, Remote, SyncMemory, TrackedRepository, change_period};

impl Work {
    pub(crate) fn move_period(&mut self, old: &TrackedRepository, branch: &Branch, remote: &Remote) {
        self.route_period(old, branch, |before| dispatch::publish_to(before, remote.clone()));
    }

    pub(crate) fn route_period(
        &mut self,
        old: &TrackedRepository,
        branch: &Branch,
        rewrite: impl FnOnce(PeriodRoute) -> PeriodRoute,
    ) {
        if let Some(row) = old.branches.0.iter().find(|r| &r.branch == branch) {
            let key = (old.repository.path.clone(), row.branch.clone());
            let route = |name: &Remote| {
                let endpoint = Endpoint {
                    remote: name.clone(),
                    branch: row.branch.clone(),
                };
                PeriodRoute {
                    pull: endpoint.clone(),
                    push: endpoint,
                }
            };
            let before = self
                .routes
                .get(&key)
                .cloned()
                .unwrap_or_else(|| route(self.destinations.get(&key).unwrap_or(&old.repository.remote)));
            let after = rewrite(before.clone());
            let remote = &after.push.remote;
            let change = change_period(row.clone(), before, after.clone());
            if change == PeriodChange::UnchangedPeriod {
                return;
            }
            self.routes.insert(key.clone(), after.clone());
            self.reviews.remove(&key);
            self.destinations.insert(key.clone(), remote.clone());
            self.activity.remove(&key);
            self.memory.remove(&key);
            self.history.remove(&key);
            self.notification_periods.remove(&key);
            self.commits.remove(&key);
            self.pulls.remove(&key);
            self.pushes.remove(&key);
            if let PeriodChange::ClosedPeriod { previous, memory } = change {
                self.periods.entry(key.clone()).or_default().push(previous);
                if memory != SyncMemory::Ready {
                    self.memory.insert(key, memory);
                }
            }
        }
    }
}
