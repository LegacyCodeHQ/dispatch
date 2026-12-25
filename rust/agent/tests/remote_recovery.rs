use dispatch::{
    AddressApproval::*, AddressKey, LiveDestination::*, RecoveryPlan::*, Remote, recover_remote,
};

#[test]
fn recovery_compares_the_approved_destination_not_just_the_name() {
    let origin = Remote("origin".into());
    let old = AddressKey("old".into());
    let new = AddressKey("new".into());
    let plan = |approval, live| recover_remote(origin.clone(), approval, live);
    let approved = || ApprovedAddress { key: old.clone() };
    let restored = || FoundDestination {
        name: origin.clone(),
        key: old.clone(),
    };
    assert_eq!(plan(approved(), restored()), ResumeOriginal);
    assert_eq!(
        plan(
            approved(),
            FoundDestination {
                name: origin.clone(),
                key: new
            }
        ),
        ReviewAddress
    );
    assert_eq!(
        plan(
            approved(),
            FoundDestination {
                name: Remote("backup".into()),
                key: old.clone()
            }
        ),
        ChooseReplacement
    );
    assert_eq!(plan(approved(), NoDestinations), AddRemoteInTerminal);
    assert_eq!(plan(NoApprovedAddress, restored()), ReviewAddress);
    assert_eq!(plan(approved(), UnreadableDestination), WaitForInspection);
}

#[test]
fn only_the_reviewed_destination_can_be_saved_and_failure_preserves_approval() {
    use dispatch::{
        ApprovalCheck::*, SaveResult::*, check_reviewed_address, save_address_approval,
    };
    let origin = Remote("origin".into());
    let approved = ApprovedAddress {
        key: AddressKey("original".into()),
    };
    let reviewed = AddressKey("reviewed".into());
    let live = |name: &str, key: &str| FoundDestination {
        name: Remote(name.into()),
        key: AddressKey(key.into()),
    };
    let check = |current| check_reviewed_address(origin.clone(), reviewed.clone(), current);
    assert_eq!(check(live("origin", "other")), RefreshReview);
    assert_eq!(check(live("other", "reviewed")), RefreshReview);
    assert_eq!(check(NoDestinations), RefreshReview);
    assert_eq!(check(UnreadableDestination), RefreshReview);
    assert_eq!(check(live("origin", "reviewed")), SaveReviewed);
    assert_eq!(
        save_address_approval(approved.clone(), reviewed.clone(), WriteFailed),
        approved
    );
    let saved = save_address_approval(approved, reviewed, WriteSucceeded);
    assert_eq!(
        recover_remote(origin, saved, live("origin", "reviewed")),
        ResumeOriginal
    );
}

#[test]
fn approved_remote_inspects_both_git_urls_without_retaining_credentials() {
    use dispatch::{
        AddressApproval::*, LiveDestination::*, RecoveryPlan::*, Remote, RepositoryPath,
    };
    use std::process::Command;
    let dir = std::env::temp_dir().join(format!(
        "dispatch-address-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = RepositoryPath(dir.to_str().unwrap().into());
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(&dir)
                .args(args)
                .status()
                .unwrap()
                .success()
        )
    };
    let adapter = dispatch_agent::new_git_impl();
    let origin = Remote("origin".into());
    let inspect = || adapter.inspect_destination(&path, &origin);
    assert_eq!(inspect().live, UnreadableDestination);
    git(&["init", "-q"]);
    assert_eq!(inspect().live, NoDestinations);
    git(&["remote", "add", "backup", "ssh://git@example.org/notes.git"]);
    assert!(matches!(inspect().live,FoundDestination{name,..} if name.0=="backup"));
    git(&[
        "remote",
        "add",
        "origin",
        "https://user:secret@example.org/team/notes.git?token=secret",
    ]);
    let first = inspect();
    let FoundDestination { name, key } = first.live.clone() else {
        panic!("expected origin")
    };
    assert_eq!(name, origin);
    assert_eq!(first.label.as_deref(), Some("example.org/team/notes"));
    assert!(!key.0.contains("secret"));
    let check = || {
        dispatch::recover_remote(
            origin.clone(),
            ApprovedAddress { key: key.clone() },
            inspect().live,
        )
    };
    git(&[
        "remote",
        "set-url",
        "origin",
        "https://example.org/team/notes.git",
    ]);
    assert_eq!(check(), ResumeOriginal);
    git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        "ssh://git@example.org/team/notes.git",
    ]);
    assert_eq!(check(), ReviewAddress);
    let push = inspect().live;
    git(&[
        "remote",
        "set-url",
        "origin",
        "https://example.org/other.git",
    ]);
    assert_ne!(inspect().live, push);
    git(&[
        "remote",
        "set-url",
        "--add",
        "--push",
        "origin",
        "ssh://git@example.org/other.git",
    ]);
    assert_eq!(inspect().live, UnreadableDestination);
    std::fs::remove_dir_all(dir).unwrap();
}
