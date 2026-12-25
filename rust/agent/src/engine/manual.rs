//! One-shot transfers run on the serialized worker and share the normal Git
//! journal. Only cancellation and connectivity can cross the worker queue.
use super::{Network, Notifications, Request, SyncPhase, Worker, clock};
use crate::sync_work::{Batch, Key};
use dispatch::{
    self as m, Git, ManualPullEvent as LE, ManualPullState as L, ManualPushEvent as PE, ManualPushState as P,
    SyncOutcome as O,
};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Transfer {
    Pull(L),
    Push(P),
}
use Transfer::{Pull, Push};
#[derive(Clone, Debug)]
pub struct ManualRow {
    pub recreation: bool,
    pub id: u64,
    pub stage: Transfer,
    pub count: Option<i32>,
    pub(crate) period: String,
    pub(crate) direction: m::Direction,
    pub(crate) remote: m::Remote,
    pub(crate) destination: String,
    pub(crate) local: String,
    pub(crate) target: String,
    pub(crate) observed: m::FetchOutcome,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) route: Option<m::PeriodRoute>,
}
impl ManualRow {
    pub(super) fn cancel(&mut self, id: u64) {
        if self.id != id {
            return;
        }
        self.stage = match self.stage {
            Pull(L::PullFetching) => Pull(m::manual_pull_step(L::PullFetching, LE::CancelManual)),
            Push(P::Publishing) => Push(m::manual_push_step(P::Publishing, PE::StopPush)),
            _ => return,
        };
        self.stop.store(true, Ordering::Release);
    }
    fn renew(&mut self) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.stop = Default::default();
    }
}
impl Worker {
    pub(super) fn manual_rows(&mut self) -> HashMap<Key, ManualRow> {
        let mut rows = HashMap::new();
        for (key, mut row) in std::mem::take(&mut self.git.offers) {
            let Some(repo) = self
                .configuration
                .repositories
                .0
                .iter()
                .find(|r| r.repository.path == key.0)
            else {
                continue;
            };
            let Some(branch) = repo
                .branches
                .0
                .iter()
                .find(|b| b.branch == key.1 && b.decision == m::BranchDecision::Tracked)
            else {
                continue;
            };
            if self.work.notification_periods.get(&key) != Some(&row.period)
                || self.work.routes.get(&key) != row.route.as_ref()
                || self.work.destinations.get(&key).unwrap_or(&repo.repository.remote) != &row.remote
                || m::effective_policy(self.configuration.policy.clone(), repo.repository.overrides.clone()).direction
                    != row.direction
                || self.work.reviews.contains(&key)
                || !row.recreation
                    && !matches!(
                        (&row.stage, &branch.state.last_outcome),
                        (Pull(_), O::NeedsPull) | (Push(_), O::NeedsPush)
                    )
            {
                continue;
            }
            let stage = match row.stage {
                Pull(L::TerminalOnly | L::OfferPull) => Pull(m::manual_pull_view(
                    row.direction.clone(),
                    row.observed.clone(),
                    if self.git.manual_safe(&key, &row) {
                        m::ManualPullCheck::SafeForward
                    } else {
                        m::ManualPullCheck::UnsafeForward
                    },
                )),
                Push(P::OfferPush | P::PublicationUnavailable) => Push(if self.git.manual_safe(&key, &row) {
                    P::OfferPush
                } else {
                    P::PublicationUnavailable
                }),
                _ => row.stage.clone(),
            };
            if row.id == 0 || stage != row.stage {
                row.renew();
            }
            row.stage = stage;
            rows.insert(key, row);
        }
        self.git.offers = rows.clone();
        rows
    }

    fn progress(&self, key: &Key, row: &ManualRow) {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .manual
            .insert(key.clone(), row.clone());
        (self.changed)();
    }

    pub(super) fn resume_verifications(&mut self, network: &Network) -> Vec<Key> {
        let mut keys = vec![];
        for (key, row) in &mut self.git.offers {
            if let Push(stage @ (P::CheckingPush | P::WaitingToVerify)) = &row.stage {
                row.stage = Push(m::manual_push_step(
                    stage.clone(),
                    PE::VerificationNetwork {
                        network: network.clone(),
                    },
                ));
                keys.push(key.clone());
            }
        }
        if network == &Network::Online {
            for key in &keys {
                if let Some(id) = self.git.offers.get(key).map(|r| r.id) {
                    self.transfer(key.clone(), id);
                }
            }
        }
        keys
    }

    pub(super) fn recreate(&mut self, key: Key, remote: m::Remote, direction: m::Direction) {
        if self.network != Some(Network::Online) || self.pending_save.is_some() || self.git.offers.contains_key(&key) {
            return;
        }
        let Some(period) = self.work.notification_periods.get(&key).cloned() else {
            return;
        };
        let Some(local) = self.git.recreate_tip(&key) else {
            return;
        };
        let mut row = ManualRow {
            recreation: true,
            id: 0,
            stage: Push(P::Publishing),
            count: None,
            period,
            direction,
            remote,
            destination: String::new(),
            local,
            target: String::new(),
            observed: m::FetchOutcome::BranchAbsent,
            stop: Default::default(),
            route: self.work.routes.get(&key).cloned(),
        };
        row.renew();
        let id = row.id;
        self.git.offers.insert(key.clone(), row);
        self.transfer(key.clone(), id);
        // A disconnect or address change before dispatch must release the
        // reservation. No Git call ran, so the decision remains outstanding.
        if self
            .git
            .offers
            .get(&key)
            .is_some_and(|r| r.id == id && r.stage == Push(P::Publishing))
        {
            self.git.offers.remove(&key);
            self.publish();
        }
    }

    pub(super) fn transfer(&mut self, key: Key, id: u64) {
        self.inspect_addresses();
        if super::address::blocked(&self.recovery, &key) {
            self.publish();
            return;
        }
        let Some(mut row) = self.manual_rows().remove(&key) else {
            self.publish();
            return;
        };
        if row.id != id
            || self.git.disconnected.load(Ordering::Acquire)
            || self.network != Some(Network::Online)
            || self.pending_save.is_some()
        {
            self.publish();
            return;
        }
        let verify = matches!(row.stage, Push(P::CheckingPush | P::WaitingToVerify));
        row.stage = match row.stage {
            Pull(L::OfferPull) => Pull(m::manual_pull_step(L::OfferPull, LE::PressPull)),
            Push(P::OfferPush) => Push(m::manual_push_step(P::OfferPush, PE::PressPush)),
            Push(P::Publishing) if row.recreation => Push(P::Publishing),
            _ if verify => Push(P::CheckingPush),
            _ => return,
        };
        self.progress(&key, &row);
        let repo = self
            .configuration
            .repositories
            .0
            .iter()
            .find(|r| r.repository.path == key.0)
            .unwrap();
        let rate =
            m::effective_policy(self.configuration.policy.clone(), repo.repository.overrides.clone()).pushes_per_hour;
        let batch = Batch {
            plans: HashMap::from([(
                key.clone(),
                (
                    m::SyncPlan::Starting {
                        decision: m::Decision::Sync,
                    },
                    rate.clone(),
                ),
            )]),
            request: Request::SyncNow {
                path: key.0.clone(),
                branch: key.1.clone(),
            },
        };
        self.git
            .begin_batch(&self.store, &self.configuration, &self.work, &batch, self.save_retry());
        let mut divergence = m::Divergence::NotDiverged;
        let mut observed_outcome = None;
        if row.recreation && !verify {
            self.git.cancel = Some(row.stop.clone());
            let result = self.git.recreate_target(&key, &row.remote).and_then(|target| {
                row.destination = target;
                self.git.create_absent(&key, &row)
            });
            self.git.cancel = None;
            let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            let stopped = row.stop.load(Ordering::Acquire);
            let refused = matches!(result, Some(m::PushOutcome::Rejected | m::PushOutcome::PushDeferred));
            if refused && !stopped {
                self.git.finish_refusal(key.clone());
            }
            row.stage = Push(m::manual_push_step(
                if stopped { P::StoppingPush } else { P::Publishing },
                if refused { PE::PushRefused } else { PE::PushReturned },
            ));
            snapshot.manual.insert(key.clone(), row.clone());
        } else if !verify {
            self.git.cancel = Some(row.stop.clone());
            let fresh = self.git.fetch(key.0.clone(), row.remote.clone(), key.1.clone());
            if !row.stop.load(Ordering::Acquire) {
                match &fresh {
                    m::FetchOutcome::Diverged { .. } => {
                        divergence = m::divergence_of(fresh.clone());
                        observed_outcome = Some(O::Diverged);
                    }
                    m::FetchOutcome::UpToDate => observed_outcome = Some(O::UpToDate),
                    m::FetchOutcome::BranchAbsent => observed_outcome = Some(O::RemoteGone),
                    _ => {}
                }
            }
            let valid = self.git.manual_matches(&key, &row);
            match row.stage {
                Pull(L::PullFetching) => {
                    {
                        let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        row.stage = if row.stop.load(Ordering::Acquire) {
                            Pull(L::PullCancelling)
                        } else if !valid {
                            Pull(L::ShowPullFailure)
                        } else {
                            Pull(m::manual_pull_step(L::PullFetching, LE::FetchFinished { fresh }))
                        };
                        snapshot.manual.insert(key.clone(), row.clone());
                    }
                    (self.changed)();
                    self.git.cancel = None;
                    row.stage = match row.stage {
                        Pull(L::PullCancelling) => Pull(m::manual_pull_step(
                            L::PullCancelling,
                            LE::CancelFinished {
                                direction: row.direction.clone(),
                                observation: row.observed.clone(),
                                check: m::ManualPullCheck::SafeForward,
                            },
                        )),
                        Pull(L::PullApplying) => Pull(m::pull_once(
                            &mut self.git,
                            key.0.clone(),
                            row.remote.clone(),
                            key.1.clone(),
                            row.direction.clone(),
                            m::ManualPullCheck::SafeForward,
                            L::PullApplying,
                        )),
                        other => other,
                    };
                }
                _ => {
                    let mut refused = false;
                    if valid && !row.stop.load(Ordering::Acquire) {
                        let result = m::push_once(
                            &mut self.git,
                            key.0.clone(),
                            row.remote.clone(),
                            key.1.clone(),
                            row.direction.clone(),
                            fresh,
                            m::PublicationTarget::ExistingTarget,
                        );
                        refused = matches!(
                            result,
                            m::SyncAttempt::Completed {
                                outcome: O::Rejected,
                                ..
                            }
                        );
                    }
                    self.git.cancel = None;
                    // Close the cancellation window under the same lock as CancelTransfer.
                    let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    let stopped = row.stop.load(Ordering::Acquire);
                    row.stage = if refused && !stopped {
                        self.git.finish_refusal(key.clone());
                        Push(m::manual_push_step(P::Publishing, PE::PushRefused))
                    } else if self.git.has_manual_intent(&key) {
                        Push(m::manual_push_step(
                            if stopped { P::StoppingPush } else { P::Publishing },
                            PE::PushReturned,
                        ))
                    } else if stopped {
                        Push(P::OfferPush)
                    } else {
                        Push(m::manual_push_step(P::Publishing, PE::PushRefused))
                    };
                    snapshot.manual.insert(key.clone(), row.clone());
                }
            }
        }
        if row.stage == Push(P::CheckingPush) && self.git.disconnected.load(Ordering::Acquire) {
            row.stage = Push(m::manual_push_step(
                P::CheckingPush,
                PE::VerificationNetwork {
                    network: Network::Offline,
                },
            ));
        }
        if row.stage == Push(P::CheckingPush) {
            self.progress(&key, &row);
            if row.recreation {
                row.stage = Push(self.git.check_creation(&key, &row));
            } else {
                let observation = self.git.verify_manual(&key, &row.remote);
                if let m::PushObservation::SplitHistory { ahead, behind } = &observation {
                    divergence = m::Divergence::DivergedBy {
                        ahead: ahead.clone(),
                        behind: behind.clone(),
                    };
                    observed_outcome = Some(O::Diverged);
                }
                row.stage = Push(m::manual_push_step(P::CheckingPush, PE::InspectedPush { observation }));
            }
        }
        if row.recreation
            && matches!(
                row.stage,
                Push(P::RecreationDecision | P::PublicationUnavailable | P::PublicationDiverged | P::OfferPush)
            )
        {
            self.git.finish_batch(&mut self.work);
            self.git.offers.remove(&key);
            self.save();
            self.publish();
            if row.stage != Push(P::RecreationDecision) {
                self.tick(Request::Scheduled);
            }
            return;
        }
        let refresh = matches!(row.stage, Push(P::PublicationAdvanced));
        self.git.finish_batch(&mut self.work);
        let outcome = observed_outcome.or_else(|| match row.stage {
            Pull(L::PullCompleted) => Some(O::FastForwarded),
            Push(P::PublicationComplete | P::PublicationAdvanced) => Some(O::Pushed),
            _ => None,
        });
        if let Some(outcome) = outcome {
            if outcome == O::Pushed {
                self.work.record_commit(&key, outcome.clone(), &row.local);
            }
            self.git.offers.remove(&key);
            let now = clock::now();
            let repo = self
                .configuration
                .repositories
                .0
                .iter_mut()
                .find(|r| r.repository.path == key.0)
                .unwrap();
            let b = repo.branches.0.iter_mut().find(|b| b.branch == key.1).unwrap();
            *b = m::attempted(
                b.clone(),
                m::Trigger::Manual,
                now.clone(),
                m::slot_start(rate, now.local_minute),
                outcome.clone(),
                m::Attempt::FirstTry,
                divergence,
            );
            self.work.memory.remove(&key);
            self.work.activity.insert(key.clone(), SyncPhase::Finished);
            if matches!(outcome, O::Diverged | O::RemoteGone) {
                self.notifications.update_failure(key.0, row.remote, key.1, outcome);
            } else {
                self.notifications.clear(key.0, key.1);
            }
        } else {
            row.renew();
            self.git.offers.insert(key, row);
        }
        self.save();
        self.publish();
        if refresh && self.pending_save.is_none() && !self.git.disconnected.load(Ordering::Acquire) {
            // Pull-only policy may consume a newer remote tip, never replay this push.
            self.tick(batch.request);
        }
    }
}
