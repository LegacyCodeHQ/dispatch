//! A single proposed write binds the worker's private tracking history to
//! the configuration supplied by Buttermilk. Neither is live during the write.
use crate::{storage, sync_work::Work};
use dispatch::{Configuration, SaveResult, SettingsStore};
use std::path::Path;

pub(crate) struct SettingsStoreImpl<'a> {
    pub path: &'a Path,
    pub candidate: &'a mut Work,
}

impl SettingsStore for SettingsStoreImpl<'_> {
    fn write_settings(&mut self, proposal: Configuration) -> SaveResult {
        self.candidate.reconcile_periods(&proposal);
        match storage::save_worker(self.path, &proposal, self.candidate) {
            Ok(()) => SaveResult::WriteSucceeded,
            Err(error) => {
                eprintln!("Dispatch couldn't save settings: {error}");
                SaveResult::WriteFailed
            }
        }
    }
}
