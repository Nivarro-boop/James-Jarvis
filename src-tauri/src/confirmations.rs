//! One-shot approvals generated locally, never using model-supplied IDs.
use crate::events::{Emitter, UiEvent};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};
use tokio::{sync::oneshot, time::Instant};

#[derive(Clone, Debug)]
pub struct OpenConfirm {
    pub id: String,
    pub title: String,
    pub detail: String,
}

struct Entry {
    expires: Instant,
    title: String,
    detail: String,
    sender: oneshot::Sender<bool>,
}

#[derive(Default)]
pub struct PendingConfirmations {
    entries: Mutex<HashMap<String, Entry>>,
}

struct Cleanup<'a> {
    pending: &'a PendingConfirmations,
    id: String,
    emit: &'a Emitter,
}
impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        self.pending.entries.lock().unwrap().remove(&self.id);
        (self.emit)(UiEvent::ConfirmResolved {
            id: self.id.clone(),
        });
    }
}

impl PendingConfirmations {
    #[cfg(test)]
    pub async fn ask(&self, title: &str, detail: &str, emit: &Emitter, lifetime: Duration) -> bool {
        self.ask_unless(title, detail, emit, lifetime, &AtomicBool::new(false))
            .await
    }

    #[cfg(test)]
    /// Wie `ask_unless`; ohne `voice` braucht die Freigabe einen Klick.
    pub async fn ask_unless(
        &self,
        title: &str,
        detail: &str,
        emit: &Emitter,
        lifetime: Duration,
        cancel: &AtomicBool,
    ) -> bool {
        self.ask_with(title, detail, false, emit, lifetime, cancel)
            .await
    }

    /// Wie `ask`, lehnt aber sofort ab, wenn `cancel` gesetzt ist. Der Stopp wird
    /// nach dem Eintragen erneut geprüft: Ein `deny_all`, das zwischen Prüfung und
    /// Eintrag lief, hätte die neue Anfrage sonst übersehen. `voice` erlaubt ein gesprochenes „Ja“.
    pub async fn ask_with(
        &self,
        title: &str,
        detail: &str,
        voice: bool,
        emit: &Emitter,
        lifetime: Duration,
        cancel: &AtomicBool,
    ) -> bool {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let expires = Instant::now() + lifetime;
        let (sender, receiver) = oneshot::channel();
        self.entries.lock().unwrap().insert(
            id.clone(),
            Entry {
                expires,
                title: title.to_string(),
                detail: detail.to_string(),
                sender,
            },
        );
        let _cleanup = Cleanup {
            pending: self,
            id: id.clone(),
            emit,
        };
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        emit(UiEvent::Confirm {
            id,
            title: title.into(),
            detail: detail.into(),
            voice,
        });
        tokio::time::timeout_at(expires, receiver)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false)
    }

    /// Denies every open request, e.g. when the user stops the running answer.
    pub fn deny_all(&self) {
        let entries: Vec<Entry> = self
            .entries
            .lock()
            .unwrap()
            .drain()
            .map(|(_, entry)| entry)
            .collect();
        for entry in entries {
            let _ = entry.sender.send(false);
        }
    }

    pub fn list(&self) -> Vec<OpenConfirm> {
        let now = Instant::now();
        self.entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, e)| e.expires > now)
            .map(|(id, e)| OpenConfirm {
                id: id.clone(),
                title: e.title.clone(),
                detail: e.detail.clone(),
            })
            .collect()
    }

    pub fn resolve(&self, id: &str, approved: bool) -> Result<(), String> {
        let entry = self
            .entries
            .lock()
            .unwrap()
            .remove(id)
            .ok_or("Freigabe ist abgelaufen oder bereits beantwortet.")?;
        if Instant::now() >= entry.expires {
            let _ = entry.sender.send(false);
            return Err("Freigabe ist abgelaufen.".into());
        }
        entry
            .sender
            .send(approved)
            .map_err(|_| "Freigabe ist nicht mehr aktiv.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn approval_is_single_use_and_ids_are_fresh() {
        let pending = Arc::new(PendingConfirmations::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let p = pending.clone();
        let ids = seen.clone();
        let emit: Emitter = Arc::new(move |event| {
            if let UiEvent::Confirm { id, .. } = event {
                assert!(uuid::Uuid::parse_str(&id).is_ok());
                assert!(p.resolve(&id, true).is_ok());
                assert!(p.resolve(&id, true).is_err());
                ids.lock().unwrap().push(id);
            }
        });
        assert!(pending.ask("a", "b", &emit, Duration::from_secs(1)).await);
        assert!(pending.ask("a", "b", &emit, Duration::from_secs(1)).await);
        let ids = seen.lock().unwrap();
        assert_ne!(ids[0], ids[1]);
        assert!(pending.entries.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn timeout_denies_and_removes_pending_request() {
        let pending = PendingConfirmations::default();
        let events = Arc::new(Mutex::new(Vec::new()));
        let copy = events.clone();
        let emit: Emitter = Arc::new(move |event| copy.lock().unwrap().push(event));
        assert!(!pending.ask("a", "b", &emit, Duration::from_millis(5)).await);
        assert!(pending.entries.lock().unwrap().is_empty());
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(UiEvent::ConfirmResolved { .. })
        ));
    }

    #[tokio::test]
    async fn stopping_denies_open_requests() {
        let pending = Arc::new(PendingConfirmations::default());
        let p = pending.clone();
        let emit: Emitter = Arc::new(move |event| {
            if let UiEvent::Confirm { .. } = event {
                p.deny_all();
            }
        });
        assert!(!pending.ask("a", "b", &emit, Duration::from_secs(60)).await);
        assert!(pending.entries.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stop_between_check_and_insert_denies_without_prompt() {
        let pending = PendingConfirmations::default();
        let events = Arc::new(Mutex::new(Vec::new()));
        let copy = events.clone();
        let emit: Emitter = Arc::new(move |event| copy.lock().unwrap().push(event));
        let cancel = AtomicBool::new(true);
        assert!(
            !pending
                .ask_unless("a", "b", &emit, Duration::from_secs(60), &cancel)
                .await
        );
        assert!(pending.entries.lock().unwrap().is_empty());
        assert!(!events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, UiEvent::Confirm { .. })));
    }

    #[tokio::test]
    async fn cancelled_request_cannot_be_approved_later() {
        let pending = PendingConfirmations::default();
        let emit: Emitter = Arc::new(|_| {});
        let mut request = Box::pin(pending.ask("a", "b", &emit, Duration::from_secs(60)));
        tokio::select! { _ = &mut request => panic!("must wait"), _ = tokio::task::yield_now() => {} }
        let id = pending
            .entries
            .lock()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .clone();
        drop(request);
        assert!(pending.resolve(&id, true).is_err());
        assert!(pending.entries.lock().unwrap().is_empty());
    }
}
