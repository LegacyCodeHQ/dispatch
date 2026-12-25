# Review

Written by buttermilk-rust from dispatch.bm on every run. Each item is an assumption of a platform's operation that nothing can check: read the implementation it names and confirm it holds. Everything else is checked by the verifier, the promises' tests or the tests' snapshots.

## Git.fetch

- read: `agent/src/git_impl.rs`, method `fetch` of `GitImpl`
- check that it holds: only an authorized creation reports a missing branch as ahead; other confirmed absences pause sync

## Git.push

- read: `agent/src/git_impl.rs`, method `push` of `GitImpl`
- check that it holds: apply pushCondition to the inspected branch, compare the expected remote tip atomically and never overwrite unrelated history

## Git.fastForward

- read: `agent/src/git_impl.rs`, method `fast_forward` of `GitImpl`
- check that it holds: a branch checked out in a worktree is fast-forwarded there, and one checked out nowhere has only its ref moved

## Workspace.openTerminal

- read: `agent/src/workspace_impl.rs`, method `open_terminal` of `WorkspaceImpl`
- check that it holds: the user's terminal opens with the folder as its working directory

## Workspace.showInFinder

- read: `agent/src/workspace_impl.rs`, method `show_in_finder` of `WorkspaceImpl`
- check that it holds: Finder opens a window on the folder

## LoginItem.enable

- read: `agent/src/login_item_impl.rs`, method `enable` of `LoginItemImpl`
- check that it holds: macOS may ask the user to approve the login item in System Settings before it starts the app at login

## Notifications.askPermission

- read: `agent/src/notifications_impl.rs`, method `ask_permission` of `NotificationsImpl`
- check that it holds: macOS shows its own prompt the first time, and afterwards only System Settings changes the answer

## Notifications.syncFailed

- read: `agent/src/notifications_impl.rs`, method `sync_failed` of `NotificationsImpl`
- check that it holds: macOS replaces a delivered notification that has the same identifier, so a branch never shows two

## Notifications.updateFailure

- read: `agent/src/notifications_impl.rs`, method `update_failure` of `NotificationsImpl`
- check that it holds: macOS replaces a delivered notification that has the same identifier, so a branch never shows two

## Notifications.clear

- read: `agent/src/notifications_impl.rs`, method `clear` of `NotificationsImpl`
- check that it holds: macOS removes the delivered notification of the branch

## Notifications.askAboutBranches

- read: `agent/src/notifications_impl.rs`, method `ask_about_branches` of `NotificationsImpl`
- check that it holds: macOS shows one notification listing the branches, and choosing it opens the menu where each is tracked or left alone

## Notifications.summarize

- read: `agent/src/notifications_impl.rs`, method `summarize` of `NotificationsImpl`
- check that it holds: macOS replaces the delivered summary, so at most one summary shows

## SettingsStore.writeSettings

- read: `agent/src/settings_store_impl.rs`, method `write_settings` of `SettingsStoreImpl`
- check that it holds: atomically replace the configuration and its staged tracking history together, leaving the prior file in place on failure
