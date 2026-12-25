use ManualPullCheck::*;
use ManualPullState::*;
use dispatch::*;

struct Probe {
    fresh: FetchOutcome,
    result: FastForwardOutcome,
    calls: Vec<&'static str>,
}
impl Git for Probe {
    fn fetch(&mut self, _: RepositoryPath, _: Remote, _: Branch) -> FetchOutcome {
        self.calls.push("fetch");
        self.fresh.clone()
    }
    fn fast_forward(&mut self, _: RepositoryPath, _: Remote, _: Branch) -> FastForwardOutcome {
        self.calls.push("fast-forward");
        self.result.clone()
    }
    fn push(&mut self, _: RepositoryPath, _: Remote, _: Branch) -> PushOutcome {
        panic!("manual pull pushed")
    }
    fn local(&mut self, _: RepositoryPath, _: Remote) -> LocalState {
        unreachable!()
    }
    fn inspect(&mut self, _: RepositoryPath) -> Inspection {
        unreachable!()
    }
}
use ManualPullEvent::*;
fn inspect(git: &mut Probe, state: ManualPullState) -> ManualPullEvent {
    inspect_manual_pull(
        git,
        RepositoryPath("/notes".into()),
        Remote("origin".into()),
        Branch("develop".into()),
        state,
    )
}
fn apply(git: &mut Probe, state: ManualPullState, check: ManualPullCheck) -> ManualPullState {
    pull_once(
        git,
        RepositoryPath("/notes".into()),
        Remote("origin".into()),
        Branch("develop".into()),
        Direction::PushOnly,
        check,
        state,
    )
}
fn attempt(git: &mut Probe, observation: FetchOutcome, check: ManualPullCheck) -> ManualPullState {
    let row = manual_pull_view(Direction::PushOnly, observation, check.clone());
    let fetching = manual_pull_step(row, PressPull);
    let event = inspect(git, fetching.clone());
    apply(git, manual_pull_step(fetching, event), check)
}

#[test]
fn cancellation_wins_before_apply_and_rechecks_availability() {
    let mut git = Probe {
        fresh: FetchOutcome::Behind,
        result: FastForwardOutcome::FastForwarded,
        calls: vec![],
    };
    let fetching = manual_pull_step(OfferPull, PressPull);
    let late = inspect(&mut git, fetching.clone());
    let stopping = manual_pull_step(fetching, CancelManual);
    assert_eq!(manual_pull_step(stopping.clone(), late), PullCancelling);
    assert_eq!(
        apply(&mut git, stopping.clone(), SafeForward),
        PullCancelling
    );
    for (check, expected) in [(SafeForward, OfferPull), (UnsafeForward, TerminalOnly)] {
        assert_eq!(
            manual_pull_step(
                stopping.clone(),
                CancelFinished {
                    direction: Direction::PushOnly,
                    observation: FetchOutcome::Behind,
                    check
                }
            ),
            expected
        );
    }
    assert_eq!(git.calls, ["fetch"]);
    assert_eq!(manual_pull_step(PullApplying, CancelManual), PullApplying);
    assert_eq!(
        apply(&mut git, PullApplying, UnsafeForward),
        ShowPullFailure
    );
    assert_eq!(git.calls, ["fetch"]);
}
#[test]
fn manual_pull_rechecks_before_applying_and_stops_on_failure() {
    let incoming = FetchOutcome::Incoming {
        count: CommitCount(3),
    };
    let mut git = Probe {
        fresh: incoming.clone(),
        result: FastForwardOutcome::FastForwarded,
        calls: vec![],
    };
    assert_eq!(
        manual_pull_view(Direction::PushOnly, incoming.clone(), SafeForward),
        OfferPull
    );
    assert_eq!(
        attempt(&mut git, incoming.clone(), UnsafeForward),
        TerminalOnly
    );
    for other in [FetchOutcome::PullReview, FetchOutcome::Ahead] {
        assert_eq!(attempt(&mut git, other, SafeForward), OrdinaryRow);
    }
    assert!(git.calls.is_empty());
    assert_eq!(
        attempt(&mut git, incoming.clone(), SafeForward),
        PullCompleted
    );
    assert_eq!(git.calls, ["fetch", "fast-forward"]);
    git.calls.clear();
    git.fresh = FetchOutcome::Diverged {
        ahead: CommitCount(1),
        behind: CommitCount(3),
    };
    assert_eq!(
        attempt(&mut git, incoming.clone(), SafeForward),
        ShowPullFailure
    );
    assert_eq!(git.calls, ["fetch"]);
    git.calls.clear();
    git.fresh = FetchOutcome::Behind;
    git.result = FastForwardOutcome::BlockedByLocalChanges;
    assert_eq!(
        attempt(&mut git, incoming.clone(), SafeForward),
        ShowPullFailure
    );
    assert_eq!(attempt(&mut git, incoming, AttemptFailed), ShowPullFailure);
    assert_eq!(git.calls, ["fetch", "fast-forward"]);
}

#[test]
fn verified_push_uses_the_same_pull_flow_as_ordinary_lag() {
    for observed in [FetchOutcome::Behind, FetchOutcome::PushReceived] {
        let mut git = Probe {
            fresh: FetchOutcome::PushReceived,
            result: FastForwardOutcome::FastForwarded,
            calls: vec![],
        };
        assert_eq!(
            attempt(&mut git, observed.clone(), UnsafeForward),
            TerminalOnly
        );
        assert_eq!(
            attempt(&mut git, observed.clone(), AttemptFailed),
            ShowPullFailure
        );
        assert!(git.calls.is_empty());
        assert_eq!(attempt(&mut git, observed, SafeForward), PullCompleted);
        assert_eq!(git.calls, ["fetch", "fast-forward"]);
    }
}
