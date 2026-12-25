use crate::open_setup::Setup;

impl Setup {
    pub fn draft(&self) -> &dispatch::SetupDraft {
        &self.draft
    }
    pub fn current(&self) -> &dispatch::Branch {
        &self.current
    }
    pub fn address(&self, remote: &dispatch::Remote) -> Option<&str> {
        self.addresses
            .iter()
            .find(|(r, _)| r == remote)
            .map(|(_, a)| a.as_str())
    }
    pub fn path(&self) -> &dispatch::RepositoryPath {
        &self.path
    }
    pub fn plan(&self, page: dispatch::SetupPage) -> dispatch::SetupPlan {
        dispatch::setup_plan(self.draft.clone(), page)
    }
}
