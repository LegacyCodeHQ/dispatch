use dispatch::{
    repository_attention, Branch, BranchReport, BranchReports, IssueCount, PullPauseReason,
    RepositoryAttention::*, RepositoryStatus::*, SyncPhase::*,
};

#[test]
fn attention_counts_distinct_branches_and_retains_a_single_cause() {
    let report = |name: &str, status, phase| BranchReport {
        branch: Branch(name.into()),
        status,
        phase,
    };
    let a = report(
        "main",
        Blocked,
        NeedsAttention {
            reason: PullPauseReason::LocalChanges,
        },
    );
    let b = report("dev", Unreachable, Idle);
    let c = report("topic", Blocked, MissingWritable);
    let d = report("release", RemoteGone, Idle);
    let e = report(
        "hotfix",
        Blocked,
        NeedsAttention {
            reason: PullPauseReason::StatusUnreadable,
        },
    );
    let summarize = |items| repository_attention(BranchReports(items));
    assert_eq!(summarize(vec![a.clone()]), OneWarning { report: a.clone() });
    assert_eq!(
        summarize(vec![a.clone(), b.clone(), c.clone()]),
        SeveralWarnings {
            warnings: IssueCount(3)
        }
    );
    assert_eq!(summarize(vec![d.clone()]), OneError { report: d.clone() });
    assert_eq!(
        summarize(vec![d.clone(), e]),
        SeveralErrors {
            errors: IssueCount(2)
        }
    );
    let mixed = MixedIssues {
        errors: IssueCount(1),
        warnings: IssueCount(2),
    };
    assert_eq!(
        summarize(vec![d.clone(), b.clone(), a.clone(), a.clone()]),
        mixed
    );
    assert_eq!(summarize(vec![a.clone(), b, d]), mixed);
    let stronger = report("main", Rejected, Idle);
    assert_eq!(
        summarize(vec![a.clone(), stronger.clone()]),
        OneError {
            report: stronger.clone()
        }
    );
    assert_eq!(
        summarize(vec![stronger.clone(), a]),
        OneError { report: stronger }
    );
    assert_eq!(summarize(vec![]), NoIssues);
    assert_eq!(
        summarize(vec![
            report("a", UpToDate, Idle),
            report("b", RetryPending, Idle),
            report(
                "c",
                Blocked,
                NeedsAttention {
                    reason: PullPauseReason::IndexLocked
                }
            ),
            report("d", Rejected, Syncing),
            report("e", RemoteGone, WaitingForNetwork),
        ]),
        NoIssues
    );
}

#[test]
fn attention_takes_priority_over_sync_progress_in_either_order() {
    use dispatch::{panel_priority, PanelPriority::*, PanelSignal::*, PanelSignals};
    let mixed = RepositoryIssues {
        summary: MixedIssues {
            errors: IssueCount(1),
            warnings: IssueCount(2),
        },
    };
    let warning = RepositoryIssues {
        summary: SeveralWarnings {
            warnings: IssueCount(2),
        },
    };
    let healthy = RepositoryIssues { summary: NoIssues };
    assert_eq!(
        panel_priority(PanelSignals(vec![
            healthy.clone(),
            RepositorySyncing,
            mixed.clone()
        ])),
        ErrorHeader
    );
    assert_eq!(
        panel_priority(PanelSignals(vec![
            mixed,
            warning.clone(),
            RepositorySyncing
        ])),
        ErrorHeader
    );
    assert_eq!(
        panel_priority(PanelSignals(vec![RepositorySyncing, warning])),
        WarningHeader
    );
    assert_eq!(
        panel_priority(PanelSignals(vec![RepositorySyncing, healthy.clone()])),
        SyncingHeader
    );
    assert_eq!(panel_priority(PanelSignals(vec![healthy])), StandardHeader);
}

#[test]
fn expired_access_follows_active_credentials_across_repositories() {
    use dispatch::{
        affected_branches, branch_affected, repository_affected, AccessImpact::*, BranchAccess,
        BranchAccessList, BranchDecision, CredentialScope, Direction::*, EndpointAccess::*, RepositoryPath,
    };
    let expired = CredentialScope("shared".into());
    let shared = Identified { scope: expired.clone() };
    let other = Identified { scope: CredentialScope("other".into()) };
    let row = |repo: &str, name: &str, direction, pull, push| BranchAccess {
        path: RepositoryPath(repo.into()),
        branch: Branch(name.into()),
        decision: BranchDecision::Tracked,
        pull_remote: dispatch::Remote("origin".into()),
        push_remote: dispatch::Remote("backup".into()),
        direction, pull, push,
    };
    let develop = row("notes", "develop", PushAndPull, shared.clone(), other.clone());
    let main = row("notes", "main", PushOnly, Unidentified, shared.clone());
    let website = row("website", "main", PullOnly, shared.clone(), Unidentified);
    let ignored = BranchAccess {
        decision: BranchDecision::LeftAlone,
        ..row("dotfiles", "ignored", PushOnly, Unidentified, shared.clone())
    };
    let rows = BranchAccessList(vec![
        develop.clone(), main.clone(),
        row("notes", "release", PushOnly, shared.clone(), other.clone()),
        website.clone(),
        row("dotfiles", "main", PullOnly, other, shared.clone()),
        row("unknown", "main", PushAndPull, Unidentified, Unidentified),
        ignored,
    ]);
    let affected = affected_branches(rows, expired);
    assert_eq!(affected.0, vec![develop, main, website]);
    for repo in ["notes", "website", "dotfiles", "unknown"] {
        let path = RepositoryPath(repo.into());
        let expected = if matches!(repo, "notes" | "website") { PauseForAccess } else { KeepRunning };
        assert_eq!(repository_affected(affected.clone(), path.clone()), expected);
        assert_eq!(branch_affected(affected.clone(), path, Branch("main".into())), expected);
    }
    assert_eq!(branch_affected(affected, RepositoryPath("notes".into()), Branch("release".into())), KeepRunning);
}

#[test]
fn shared_access_counts_once_per_repository_and_sets_header_priority() {
    use dispatch::{
        affected_branches, panel_priority, repository_access_attention, AccessCause::*,
        BranchAccess, BranchAccessList, BranchDecision, CredentialScope, Direction, EndpointAccess,
        PanelPriority::*, PanelSignal::*, PanelSignals, RepositoryPath,
    };
    let shared = CredentialScope("shared".into());
    let row = |repo: &str, name: &str| BranchAccess {
        path: RepositoryPath(repo.into()),
        branch: Branch(name.into()),
        decision: BranchDecision::Tracked,
        pull_remote: dispatch::Remote("origin".into()),
        push_remote: dispatch::Remote("backup".into()),
        direction: Direction::PushOnly,
        pull: EndpointAccess::Unidentified,
        push: EndpointAccess::Identified { scope: shared.clone() },
    };
    let rows = BranchAccessList(vec![row("notes", "main"), row("notes", "develop"), row("website", "main")]);
    let affected = affected_branches(rows, shared.clone());
    let summary = |repo: &str, cause, reports| repository_access_attention(
        BranchReports(reports), affected.clone(), RepositoryPath(repo.into()), cause,
    );
    let warning = BranchReport { branch: Branch("other".into()), status: Unreachable, phase: Idle };
    let error = BranchReport { branch: Branch("release".into()), status: Rejected, phase: Finished };
    let notes = summary("notes", ExpiredCredential, vec![]);
    assert_eq!(notes, AuthenticationExpired);
    assert_eq!(summary("website", ExpiredCredential, vec![]), AuthenticationExpired);
    assert_eq!(summary("notes", FailedAuthentication, vec![]), AuthenticationFailed);
    assert_eq!(summary("dotfiles", ExpiredCredential, vec![]), NoIssues);
    let unrelated = summary("dotfiles", ExpiredCredential, vec![warning.clone()]);
    assert_eq!(unrelated, OneWarning { report: warning.clone() });
    assert_eq!(summary("notes", ExpiredCredential, vec![warning.clone(), warning.clone(), error]),
        MixedIssues { errors: IssueCount(2), warnings: IssueCount(1) });
    let signals = |attention| PanelSignals(vec![RepositoryIssues { summary: unrelated.clone() },
        RepositoryIssues { summary: attention }, RepositorySyncing]);
    assert_eq!(panel_priority(signals(notes)), ErrorHeader);
    let recovered = repository_access_attention(BranchReports(vec![]), BranchAccessList(vec![]),
        RepositoryPath("notes".into()), ExpiredCredential);
    assert_eq!(panel_priority(signals(recovered)), WarningHeader);
}

#[test]
fn permission_denial_only_pauses_tracked_routes_using_that_repository_remote() {
    use dispatch::{
        permission_affected_branches, repository_access_attention, AccessCause::DeniedRemote,
        BranchAccess, BranchAccessList, BranchDecision, CredentialScope, Direction::*,
        EndpointAccess::Identified, Remote, RepositoryPath,
    };
    let origin = Remote("origin".into());
    let notes = RepositoryPath("notes".into());
    let shared = Identified { scope: CredentialScope("shared".into()) };
    let row = |name: &str, direction| BranchAccess {
        path: notes.clone(),
        branch: Branch(name.into()),
        decision: BranchDecision::Tracked,
        direction,
        pull: shared.clone(),
        push: shared.clone(),
        pull_remote: origin.clone(),
        push_remote: Remote("backup".into()),
    };
    let main = row("main", PushAndPull);
    let develop = BranchAccess { push_remote: origin.clone(), ..row("develop", PushOnly) };
    let website = RepositoryPath("website".into());
    let rows = BranchAccessList(vec![
        main.clone(),
        BranchAccess { path: website.clone(), ..main.clone() },
        row("release", PushOnly),
        BranchAccess { decision: BranchDecision::LeftAlone, ..row("ignored", PullOnly) },
        develop.clone(),
    ]);
    let affected = permission_affected_branches(rows, notes.clone(), origin);
    assert_eq!(affected.0, vec![main, develop]);
    let summary = |path| repository_access_attention(
        BranchReports(vec![]), affected.clone(), path, DeniedRemote,
    );
    assert_eq!(summary(notes), PermissionDenied);
    assert_eq!(summary(website), NoIssues);
}

#[test]
fn confirmed_route_conflict_outranks_automatic_verification_warning() {
    use dispatch::{
        panel_priority, review_for, reviewed_report, EndpointHistory::*, PanelPriority::*,
        PanelSignal::RepositoryIssues, PanelSignals, RouteReview::ClearRoute,
    };
    let report = BranchReport { branch: Branch("main".into()), status: Blocked, phase: VerificationWarning };
    let summary = |row| repository_attention(BranchReports(vec![row]));
    let warning = summary(report.clone());
    assert_eq!(warning, OneWarning { report: report.clone() });
    let review = review_for(Independent, ClearRoute);
    let conflict = reviewed_report(review.clone(), report.clone());
    assert_eq!(conflict.phase, ConflictingRemotes);
    let error = summary(conflict.clone());
    assert_eq!(error, OneError { report: conflict });
    let signal = |summary| RepositoryIssues { summary };
    assert_eq!(panel_priority(PanelSignals(vec![signal(warning.clone()), signal(error)])), ErrorHeader);
    assert_eq!(reviewed_report(review_for(Compatible, review), report.clone()), report);
    assert_eq!(panel_priority(PanelSignals(vec![signal(warning)])), WarningHeader);
}
