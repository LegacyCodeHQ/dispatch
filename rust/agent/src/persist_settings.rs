//! Dispatch the generated transaction with the same staged work that
//! the worker will install if the model authorizes activation.
use crate::{settings_store_impl::SettingsStoreImpl, sync_work::Work};
use dispatch::{Configuration, Notifications, SaveRetry, SettingsCommit, SettingsEffect};
use std::path::Path;

pub(crate) fn persist(
    path: &Path, candidate: &mut Work, notifications: &mut dyn Notifications,
    previous: Configuration, proposal: Configuration, pending: SaveRetry, effect: SettingsEffect,
) -> SettingsCommit {
    let mut store = SettingsStoreImpl { path, candidate };
    dispatch::persist_settings(&mut store, notifications, previous, proposal, pending, effect)
}
