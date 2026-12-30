//! Session-scoped access incidents. Never accept a repo path from a notification.
use super::{Command, Worker};
use crate::sync_work::Key;
use dispatch::{
    AccessCause, AuthEvent, AuthPhase, AuthRequest, AuthRoute, Network, Remote, RepositoryPath,
    Request, auth_transition,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Incident {
    pub id: String,
    pub path: RepositoryPath,
    pub remote: Remote,
    pub cause: AccessCause,
    pub route: AuthRoute,
    pub phase: AuthPhase,
    pub targets: Vec<Key>,
    periods: Vec<Option<String>>,
    endpoint: Option<dispatch::RemoteEndpoint>,
    write: bool,
    posted: bool,
}

fn notice_action(route: &AuthRoute) -> (&'static str, &'static str) {
    match route {
        AuthRoute::ProviderAvailable => ("authenticate", "Authenticate"),
        AuthRoute::TerminalRequired => ("terminal", "Open Terminal"),
    }
}

fn notice_content(path: &RepositoryPath, remote: &Remote, route: &AuthRoute)
    -> (&'static str, String, &'static str, &'static str)
{
    let (action, label) = notice_action(route);
    let repo = crate::repository_name(&path.0);
    ("Authentication required", format!("{repo} · {}\nSyncing is paused.", remote.0), action, label)
}

impl Incident {
    pub fn applies(&self, path: &str) -> bool {
        self.targets.iter().any(|(p, _)| p.0 == path)
    }

    pub fn action(&self) -> &'static str {
        notice_action(&self.route).0
    }

    fn step(&mut self, event: AuthEvent) -> AuthRequest {
        let plan = auth_transition(self.phase.clone(), event, self.route.clone());
        self.phase = plan.phase;
        plan.request
    }

    fn post(&mut self, permitted: bool) {
        if !permitted || self.posted {
            return;
        }
        let (title, body, action, label) = notice_content(&self.path, &self.remote, &self.route);
        let notice = rune_notify::Notification::new(&self.id, title)
            .body(body)
            .group("dispatch-access")
            .info("access-id", &self.id)
            .action(action, label);
        self.posted = rune_notify::post(&notice);
    }
}

impl Worker {
    pub(super) fn reconcile_auth(&mut self, issues: &[crate::AccessIssue], permission: bool) {
        let mut old = std::mem::take(&mut self.notifications.auth);
        let mut next = Vec::new();
        for issue in issues {
            if issue.cause == AccessCause::DeniedRemote {
                continue;
            }
            let path = &issue.path;
            let remote = &issue.remote;
            let mut targets: Vec<Key> = issue
                .affected
                .0
                .iter()
                .map(|r| (r.path.clone(), r.branch.clone()))
                .filter(|k| !super::address::blocked(&self.recovery, k))
                .collect();
            targets.sort_by(|a, b| (&a.0.0, &a.1.0).cmp(&(&b.0.0, &b.1.0)));
            if !targets.iter().any(|k| &k.0 == path) {
                continue;
            }
            let periods: Vec<_> = targets
                .iter()
                .map(|k| self.work.notification_periods.get(k).cloned())
                .collect();
            let endpoint = self
                .work
                .approved
                .get(&(path.clone(), remote.clone()))
                .map(|v| dispatch::RemoteEndpoint { name: remote.clone(), address: v.0.clone() });
            if next.iter().any(|i: &Incident| {
                i.targets == targets
                    && i.write == issue.write
                    && (&i.remote == remote || issue.scope.is_some())
            }) {
                continue;
            }
            let mut current = if let Some(index) = old.iter().position(|i| {
                &i.path == path
                    && &i.remote == remote
                    && i.write == issue.write
                    && i.targets == targets
                    && i.periods == periods
                    && i.endpoint == endpoint
            }) {
                old.remove(index)
            } else {
                let route = self.git.auth_route(path, remote, issue.write);
                let mut i = Incident {
                    cause: issue.cause.clone(),
                    id: format!("access:{}", crate::sync_work::fresh_period()),
                    path: path.clone(),
                    remote: remote.clone(),
                    targets,
                    periods,
                    endpoint,
                    route,
                    phase: AuthPhase::AuthReady,
                    write: issue.write,
                    posted: false,
                };
                if i.step(AuthEvent::AuthNeeded) != AuthRequest::PostAccessNotice {
                    continue;
                }
                i
            };
            current.post(permission);
            next.push(current);
        }
        for mut stale in old {
            if stale.step(AuthEvent::AuthInvalidated) == AuthRequest::ClearAccessNotice
                && stale.posted
            {
                rune_notify::remove(&[stale.id.as_str()]);
            }
        }
        self.notifications.auth = next;
    }

    pub(super) fn recover_access(&mut self, id: String, event: AuthEvent) {
        if !matches!(
            event,
            AuthEvent::CheckAccess | AuthEvent::AuthPanelAction | AuthEvent::AuthNoticeAction
        ) {
            return;
        }
        self.inspect_addresses();
        let Some(incident) = self.notifications.auth.iter_mut().find(|i| i.id == id) else {
            crate::platform_log::record("access.check result=stale_incident");
            return;
        };
        if incident
            .targets
            .iter()
            .any(|k| super::address::blocked(&self.recovery, k))
        {
            crate::platform_log::record("access.check result=address_review_required");
            self.publish();
            return;
        }
        let path = incident.path.clone();
        let remote = incident.remote.clone();
        if incident.endpoint.as_ref().is_some_and(|endpoint| {
            !self.git.endpoint_is_current(&path.0, endpoint)
        }) {
            crate::platform_log::record("access.check result=address_changed");
            self.publish();
            return;
        }
        let request = incident.step(event);
        if request == AuthRequest::OpenAccessTerminal {
            self.handle(Command::OpenInTerminal { path });
            self.publish();
            return;
        }
        if !matches!(
            request,
            AuthRequest::StartProvider | AuthRequest::VerifySilently
        ) {
            return;
        }
        let targets = incident.targets.clone();
        let mut original = incident.clone();
        let write = incident.write;
        let checked_endpoint = incident.endpoint.clone();
        self.publish();
        let interactive = request == AuthRequest::StartProvider;
        let online = self.network == Some(Network::Online);
        crate::platform_log::record(&format!(
            "access.check started write={write} interactive={interactive} network={:?}", self.network,
        ));
        // A read probe cannot prove write permission. Reuse the normal guarded
        // push path for a failed write so leases and recovery checks still apply.
        let mut retried = None;
        let result = if !online {
            crate::platform_log::record("access.check result=network_not_online");
            AuthEvent::AuthUnsuccessful
        } else if write {
            let endpoint = (path.clone(), remote.clone());
            self.git.verified_push = None;
            if let Some(b) = self.git.failed_push.get(&endpoint).cloned()
                && targets.contains(&(path.clone(), b.clone()))
            {
                if interactive {
                    self.git.allow_login = Some(endpoint.clone());
                }
                retried = Some((path.clone(), b.clone()));
                self.tick(Request::SyncNow {
                    path: path.clone(),
                    branch: b,
                });
                self.git.allow_login = None;
            } else {
                crate::platform_log::record("access.check result=no_guarded_push_candidate");
            }
            if self.git.verified_push.take() == Some(endpoint) {
                AuthEvent::AuthVerified
            } else {
                AuthEvent::AuthUnsuccessful
            }
        } else {
            self.git.verify_access(&path, &remote, interactive)
        };
        crate::platform_log::record(&format!(
            "access.check finished result={result:?} attempted_write_retry={}", retried.is_some(),
        ));
        if checked_endpoint.as_ref().is_some_and(|endpoint| {
            !self.git.endpoint_is_current(&path.0, endpoint)
        }) {
            crate::platform_log::record("access.check result=address_changed_during_check");
            self.inspect_addresses();
            self.publish();
            return;
        }
        // A guarded push publishes its own snapshot and may already have
        // retired this incident. Keep the original plan for the remaining rows.
        if original.step(result) == AuthRequest::ClearAndSync {
            if let Some(index) = self.notifications.auth.iter().position(|i| i.id == id) {
                if self.notifications.auth.remove(index).posted {
                    rune_notify::remove(&[id.as_str()]);
                }
            }
            self.snapshot
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .access_success = Some((
                targets.iter().map(|(p, _)| p.0.clone()).collect(),
                std::time::Instant::now(),
            ));
            self.publish();
            for (p, b) in targets {
                if self.work.paused.contains(&p)
                    || retried.as_ref() == Some(&(p.clone(), b.clone()))
                {
                    continue;
                }
                self.tick(Request::SyncNow { path: p, branch: b });
                if self
                    .notifications
                    .auth
                    .iter()
                    .any(|i| i.path == path && i.remote == remote)
                {
                    break;
                }
            }
        } else if let Some(current) = self.notifications.auth.iter_mut().find(|i| i.id == id) {
            current.phase = original.phase;
        }
        self.publish();
    }
}

#[test]
fn auth_notification_content_and_action_match_route() {
    let path = RepositoryPath("/code/notes".into());
    let remote = Remote("origin".into());
    for (route, action, label, expected) in [
        (AuthRoute::ProviderAvailable, "authenticate", "Authenticate", AuthRequest::StartProvider),
        (AuthRoute::TerminalRequired, "terminal", "Open Terminal", AuthRequest::OpenAccessTerminal),
    ] {
        assert_eq!(notice_content(&path, &remote, &route),
            ("Authentication required", "notes · origin\nSyncing is paused.".into(), action, label));
        let plan = |event| auth_transition(AuthPhase::AuthPaused, event, route.clone()).request;
        assert_eq!(plan(AuthEvent::AuthNoticeBody), AuthRequest::RevealAccessPanel);
        assert_eq!(plan(AuthEvent::AuthNoticeAction), expected);
        assert_eq!(plan(AuthEvent::AuthPanelAction), expected);
    }
}
