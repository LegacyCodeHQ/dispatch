//! Serialize work admission with restart requests. A lease includes time in the queue.
use dispatch::{
    DispatchAdmission, DispatchOperation, UpdateEvent, UpdatePhase, UpdateRequest, UpdateSurface,
    UpdateWork,
};
use std::sync::{Arc, Mutex};
type Listener = Arc<dyn Fn(UpdateRequest) + Send + Sync>;
struct State {
    phase: UpdatePhase,
    version: String,
    result: dispatch::LookupResult,
    active: usize,
    listener: Option<Listener>,
}
#[derive(Clone)]
pub struct Updates(Arc<Mutex<State>>);
impl Default for Updates {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            phase: UpdatePhase::UpdateIdle,
            version: String::new(),
            result: dispatch::LookupResult::NoResult,
            active: 0,
            listener: None,
        })))
    }
}
pub struct WorkLease(Updates);
impl Drop for WorkLease {
    fn drop(&mut self) {
        self.0.advance(UpdateEvent::WorkFinished, None);
    }
}
impl Updates {
    pub fn listen(&self, f: impl Fn(UpdateRequest) + Send + Sync + 'static) {
        self.0.lock().unwrap().listener = Some(Arc::new(f));
    }
    pub fn view(&self) -> (UpdateSurface, String) {
        let s = self.0.lock().unwrap();
        (
            dispatch::update_access(s.phase.clone()).surface,
            s.version.clone(),
        )
    }
    pub fn allows(&self, op: DispatchOperation) -> bool {
        dispatch::admit_during_update(self.0.lock().unwrap().phase.clone(), op)
            == DispatchAdmission::PassUpdateGate
    }
    pub fn begin(&self, op: DispatchOperation) -> Option<WorkLease> {
        let mut s = self.0.lock().unwrap();
        if dispatch::admit_during_update(s.phase.clone(), op) != DispatchAdmission::PassUpdateGate {
            return None;
        }
        s.active += 1;
        Some(WorkLease(self.clone()))
    }
    pub fn about(&self) -> (UpdatePhase, dispatch::LookupResult, String) {
        let s = self.0.lock().unwrap();
        (s.phase.clone(), s.result.clone(), s.version.clone())
    }
    pub fn manual(&self) -> dispatch::LookupAction {
        let mut s = self.0.lock().unwrap();
        let action = dispatch::manual_lookup(s.phase.clone());
        if action == dispatch::LookupAction::StartLookup {
            let plan = dispatch::update_transition(
                s.phase.clone(),
                UpdateEvent::CheckScheduled,
                UpdateWork::WorkIdle,
            );
            s.phase = plan.phase;
            s.version.clear();
            s.result = dispatch::LookupResult::NoResult;
            let listener = s.listener.clone();
            drop(s);
            if let Some(f) = listener {
                f(plan.request);
            }
        }
        action
    }
    pub fn downloading(&self, version: String) {
        self.advance(UpdateEvent::DownloadStarted, Some(version))
    }
    pub fn finish_lookup(&self, outcome: dispatch::LookupOutcome) {
        let mut s = self.0.lock().unwrap();
        let result = dispatch::lookup_result(s.phase.clone(), outcome);
        if result == dispatch::LookupResult::NoResult {
            return;
        }
        s.result = result;
        s.phase = dispatch::update_transition(
            s.phase.clone(),
            UpdateEvent::BackgroundEnded,
            UpdateWork::WorkIdle,
        )
        .phase;
        let listener = s.listener.clone();
        drop(s);
        if let Some(f) = listener {
            f(UpdateRequest::NoUpdateRequest);
        }
    }
    pub fn prepared(&self, version: String) {
        self.advance(UpdateEvent::UpdatePrepared, Some(version));
    }
    pub fn event(&self, e: UpdateEvent) {
        if !matches!(e, UpdateEvent::UpdatePrepared | UpdateEvent::WorkFinished) {
            self.advance(e, None);
        }
    }
    fn advance(&self, e: UpdateEvent, version: Option<String>) {
        let mut s = self.0.lock().unwrap();
        if e == UpdateEvent::WorkFinished {
            s.active -= 1;
            if s.active != 0 {
                return;
            }
        }
        let work = if s.active == 0 {
            UpdateWork::WorkIdle
        } else {
            UpdateWork::WorkActive
        };
        let plan = dispatch::update_transition(s.phase.clone(), e, work);
        if plan.phase == s.phase {
            return;
        }
        if let Some(v) = version {
            s.version = v
        }
        s.phase = plan.phase;
        let listener = s.listener.clone();
        drop(s);
        if let Some(f) = listener {
            f(plan.request)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use dispatch::DispatchOperation::*;
    use dispatch::UpdateEvent::*;
    #[test]
    fn drain_and_cancel() {
        let u = Updates::default();
        let first = u.begin(ManualSync).unwrap();
        let last = u.begin(EditSettings).unwrap();
        u.prepared("0.1.2".into());
        u.event(RestartRequested);
        assert!(u.begin(ScheduledSync).is_none());
        drop(first);
        assert_eq!(u.view().0, UpdateSurface::WaitingNotice);
        u.event(CancelRestart);
        drop(last);
        assert_eq!(u.view(), (UpdateSurface::ReadyNotice, "0.1.2".into()));
        assert!(u.begin(ManualSync).is_some());
    }
    #[test]
    fn only_last_completion_requests_install() {
        let u = Updates::default();
        let (tx, rx) = std::sync::mpsc::channel();
        u.listen(move |r| {
            if r != UpdateRequest::NoUpdateRequest {
                tx.send(r).unwrap();
            }
        });
        let active = u.begin(ScheduledSync).unwrap();
        u.prepared("1".into());
        u.prepared("2".into());
        u.event(RestartRequested);
        assert!(rx.try_recv().is_err());
        std::thread::spawn(move || drop(active)).join().unwrap();
        u.event(RestartRequested);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [UpdateRequest::InstallPrepared]
        );
        assert_eq!(u.view().1, "1");
        assert!(!u.allows(QuitCommand));
        assert!(u.allows(InstallerQuit));
        u.event(InstallationFailed);
        assert!(u.allows(EditSettings));
        u.event(RetryInstallation);
        assert_eq!(rx.try_recv().unwrap(), UpdateRequest::RetryPrepared);
    }
}

#[test]
fn manual_lookup_is_single_flight_and_late_errors_cannot_drop_ready_updates() {
    use dispatch::{LookupAction::*, LookupOutcome::*, LookupResult::*};
    let u = Updates::default();
    assert_eq!(u.manual(), StartLookup);
    assert_eq!(u.manual(), ShowAbout);
    u.finish_lookup(LookupCurrent);
    assert_eq!(u.about().1, AlreadyCurrent);
    assert_eq!(u.manual(), StartLookup);
    u.downloading("2".into());
    assert_eq!(u.manual(), ShowAbout);
    u.finish_lookup(LookupError);
    assert_eq!(u.about().1, DownloadError);
    u.manual();
    u.prepared("3".into());
    u.finish_lookup(LookupError);
    assert_eq!(u.view(), (UpdateSurface::ReadyNotice, "3".into()));
    u.event(UpdateEvent::RestartRequested);
    assert_eq!(u.manual(), IgnoreLookup);
}
