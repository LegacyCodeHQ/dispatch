use dispatch::{failure_click_row, Branch, FailureClickRow, RepositoryPath, RepositoryStatus};

#[test]
fn a_failure_click_selects_only_the_live_path_and_branch() {
    use RepositoryStatus::*;
    for status in [Rejected, Pushed, FastForwarded, UpToDate] {
        let click = |path: &str, branch: &str| failure_click_row(
            RepositoryPath("/work/notes".into()), Branch("develop".into()),
            RepositoryPath(path.into()), Branch(branch.into()), status.clone(),
        );
        assert_eq!(click("/other/notes", "develop"), FailureClickRow::OtherRow);
        assert_eq!(click("/work/notes", "main"), FailureClickRow::OtherRow);
        assert_eq!(click("/work/notes", "develop"), FailureClickRow::FlashLiveBranch { status });
    }
}
