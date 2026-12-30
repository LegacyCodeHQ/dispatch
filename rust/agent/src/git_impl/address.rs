//! Match the effective Git endpoints independently of their abbreviated UI labels.
use super::{GitImpl, display_address};
use dispatch::{AddressKey, LiveDestination, Remote, RepositoryPath};
use std::io::Write;
use std::process::Stdio;

pub struct DestinationInspection {
    pub live: LiveDestination,
    pub label: Option<String>,
}

fn endpoint(url: &str) -> Option<String> {
    if url.is_empty() || url.chars().any(char::is_control) {
        return None;
    }
    if let Some((scheme, rest)) = url.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git" | "file") {
            return None;
        }
        let rest = rest.split(['?', '#']).next()?;
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        if (host.is_empty() && scheme != "file") || path.is_empty() {
            return None;
        }
        return Some(format!("{scheme}://{host}/{path}"));
    }
    if let Some((host, path)) = url.split_once(':') {
        if !host.contains('/') {
            let host = host.rsplit('@').next()?;
            if host.is_empty() || path.is_empty() || path.starts_with(':') {
                return None;
            }
            return Some(format!("scp:{host}:{path}"));
        }
    }
    Some(format!("local:{url}"))
}

impl GitImpl {
    pub fn inspect_destination(
        &self,
        path: &RepositoryPath,
        expected: &Remote,
    ) -> DestinationInspection {
        use LiveDestination::*;
        let empty = |live| DestinationInspection { live, label: None };
        let Some(names) = self.remotes(&path.0) else {
            return empty(UnreadableDestination);
        };
        let Some(name) = names
            .iter()
            .find(|n| **n == expected.0)
            .or_else(|| names.first())
        else {
            return empty(NoDestinations);
        };
        let Some((key, label)) = self.address_pair(&path.0, name) else {
            return empty(UnreadableDestination);
        };
        DestinationInspection {
            live: FoundDestination {
                name: Remote(name.clone()),
                key,
            },
            label,
        }
    }

    pub(crate) fn remote_endpoint(&self, dir: &str, remote: &Remote) -> Option<dispatch::RemoteEndpoint> {
        let (address, _) = self.address_pair(dir, &remote.0)?;
        Some(dispatch::RemoteEndpoint { name: remote.clone(), address })
    }

    pub(crate) fn endpoint_is_current(&self, dir: &str, expected: &dispatch::RemoteEndpoint) -> bool {
        self.remote_endpoint(dir, &expected.name).is_some_and(|live|
            dispatch::remote_endpoint_relation(expected.clone(), live) == dispatch::RouteComparison::UnchangedRoute)
    }

    pub(crate) fn address_pair(&self, dir: &str, name: &str) -> Option<(AddressKey, Option<String>)> {
        let read = |args: &[&str]| {
            let output = self.command(dir, args).output().ok()?;
            if !output.status.success() || !output.stderr.is_empty() {
                return None;
            }
            let text = String::from_utf8(output.stdout).ok()?;
            let value = endpoint(text.strip_suffix('\n')?)?;
            // Relative Git paths resolve against the worktree, so the same
            // spelling in another clone can point to a different repository.
            if let Some(local) = value.strip_prefix("local:") {
                let absolute = std::path::Path::new(dir).join(local);
                let resolved = absolute.canonicalize().unwrap_or(absolute);
                return Some(format!("local:{}", resolved.to_str()?));
            }
            Some(value)
        };
        let fetch = read(&["remote", "get-url", "--all", "--", name])?;
        let push = read(&["remote", "get-url", "--push", "--all", "--", name])?;
        let mut child = self
            .command(dir, &["hash-object", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let written = write!(child.stdin.take()?, "{fetch}\0{push}");
        let result = child.wait_with_output().ok()?;
        written.ok()?;
        if !result.status.success() {
            return None;
        }
        let key = AddressKey(String::from_utf8(result.stdout).ok()?.trim().into());
        let label = |value: &str| {
            if value.starts_with("local:") {
                None
            } else {
                display_address(value.strip_prefix("scp:").unwrap_or(value))
            }
        };
        let text = if fetch == push {
            label(&fetch)
        } else {
            label(&fetch)
                .zip(label(&push))
                .map(|(a, b)| format!("Pull from {a} · Push to {b}"))
        };
        Some((key, text))
    }
}
