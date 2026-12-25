use crate::open_setup::Setup;

impl Setup {
    pub fn edit(&mut self, page: dispatch::SetupPage, edit: dispatch::SetupEdit) {
        self.draft = dispatch::edit_setup(self.draft.clone(), page, edit);
    }
}
