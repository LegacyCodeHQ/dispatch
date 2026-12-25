use dispatch::{
    repository_discoveries, Branch, DiscoveryCount, NewBranch, NewBranches, RepositoryPath,
};

#[test]
fn count_only_undecided_branches_for_this_repository() {
    let path = |p: &str| RepositoryPath(p.into());
    let item = |p: &str, b: &str| NewBranch {
        path: path(p),
        branch: Branch(b.into()),
    };
    let mut pending = NewBranches(vec![
        item("/a/web", "topic"),
        item("/b/web", "topic"),
        item("/a/web", "fix"),
    ]);
    let count = |items: &NewBranches, p| repository_discoveries(path(p), items.clone());
    assert_eq!(count(&pending, "/a/web"), DiscoveryCount(2));
    assert_eq!(count(&pending, "/b/web"), DiscoveryCount(1));
    assert_eq!(count(&pending, "/other"), DiscoveryCount(0));
    pending.0.pop();
    assert_eq!(count(&pending, "/a/web"), DiscoveryCount(1));
    pending.0.remove(0);
    assert_eq!(count(&pending, "/a/web"), DiscoveryCount(0));
    assert_eq!(count(&pending, "/b/web"), DiscoveryCount(1));
}

#[test]
fn single_discovery_opens_only_its_still_pending_branch() {
    use dispatch::{discovery_click, DiscoveryClick::*};
    let item = |p: &str, b: &str| NewBranch {
        path: RepositoryPath(p.into()),
        branch: Branch(b.into()),
    };
    let target = item("/code/website", "feature/search");
    let mut pending = NewBranches(vec![
        item("/other/website", "feature/search"),
        item("/code/website", "hotfix/login"),
    ]);
    let click = |list: &NewBranches| discovery_click(target.clone(), list.clone());
    assert_eq!(click(&pending), NoPendingTarget);
    pending.0.insert(0, target.clone());
    assert_eq!(click(&pending), OpenNewBranches);
    pending.0.remove(0);
    assert_eq!(click(&pending), NoPendingTarget);
    assert_eq!(click(&NewBranches(vec![])), NoPendingTarget);
}

#[test]
fn group_click_reveals_only_repositories_with_matching_pending_branches() {
    use dispatch::{discovery_group_row, DiscoveryLanding::*};
    let item = |p: &str, b: &str| NewBranch { path: RepositoryPath(p.into()), branch: Branch(b.into()) };
    let mut sent = NewBranches(vec![item("/a/web", "search"), item("/a/web", "login")]);
    let mut pending = NewBranches(vec![item("/a/web", "login"), item("/b/web", "docs"), item("/other", "new")]);
    let row = |p: &str, s: &NewBranches, live: &NewBranches| discovery_group_row(RepositoryPath(p.into()), s.clone(), live.clone());
    assert_eq!(row("/a/web", &sent, &pending), RevealSection);
    assert_eq!(row("/b/web", &sent, &pending), SkipDiscoveryRow);
    sent.0.push(item("/b/web", "docs"));
    for path in ["/a/web", "/b/web"] {
        assert_eq!(row(path, &sent, &pending), FlashRepository);
    }
    assert_eq!(row("/other", &sent, &pending), SkipDiscoveryRow);
    pending.0.remove(0);
    assert_eq!(row("/a/web", &sent, &pending), SkipDiscoveryRow);
    assert_eq!(row("/b/web", &sent, &pending), FlashRepository);
    assert_eq!(row("/b/web", &sent, &NewBranches(vec![])), SkipDiscoveryRow);
}
