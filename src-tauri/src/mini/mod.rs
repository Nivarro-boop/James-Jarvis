//! Ein ausgewähltes Fenster, ein begrenzter Auftrag und höchstens eine offene Freigabe.
//! Bilder und das vollständige Responses-Protokoll bleiben nur im Arbeitsspeicher.
mod api;
#[cfg(test)]
mod tests;

use anyhow::{anyhow, bail, ensure, Context, Result};
pub(crate) use api::Action;
pub(crate) use api::Api;
use api::Model;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use uuid::Uuid;

const SESSION_LIMIT: Duration = Duration::from_secs(300);
const MAX_REQUESTS: u8 = 10;
const MAX_INPUTS: usize = 12;
const EXPIRED: &str = "Die Freigabe ist abgelaufen. Lade eine neue Vorschau.";
const CANCELLED: &str = "Mini wurde gestoppt.";

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Target {
    pub id: String,
    pub title: String,
    pub program: String,
    pub control: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub target: Target,
    pub image: String,
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub native: (i32, i32),
    #[serde(skip)]
    pub focus: isize,
}

#[derive(Clone, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub prompt: String,
    pub model: Model,
    pub control: bool,
}

#[derive(Serialize, Debug)]
pub struct View {
    phase: &'static str,
    frame: Frame,
    ticket: Option<String>,
    action: Option<Action>,
    message: String,
    requests: u8,
    executed: usize,
}

#[derive(Clone)]
pub struct Stop {
    deadline: Instant,
    cancelled: watch::Receiver<bool>,
}
impl Stop {
    pub fn check(&self) -> Result<()> {
        ensure!(
            !*self.cancelled.borrow() && self.cancelled.has_changed().is_ok(),
            "{CANCELLED}"
        );
        ensure!(Instant::now() < self.deadline, "{EXPIRED}");
        Ok(())
    }
    pub async fn until<T>(
        &self,
        future: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut stop = self.cancelled.clone();
        self.check()?;
        tokio::select! {
            biased;
            _ = stop.changed()=>bail!(CANCELLED),
            _ = tokio::time::sleep_until(self.deadline.into())=>bail!(EXPIRED),
            result = future=>{self.check()?; result}
        }
    }
}

pub trait Desktop: Send + Sync + 'static {
    fn capture(&self, window: &str) -> Result<Frame>;
    fn apply(&self, expected: &Frame, action: &Action, stop: &Stop) -> Result<()>;
}

async fn capture(desktop: Arc<dyn Desktop>, window: String) -> Result<Frame> {
    let frame = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::task::spawn_blocking(move || desktop.capture(&window)),
    )
    .await
    .context("Das Fenster antwortet nicht.")?
    .context("Das Fenster ließ sich nicht aufnehmen.")??;
    ensure!(
        frame.image.len() <= 1_500_000 && frame.width > 0 && frame.height > 0,
        "Die Fenstervorschau ist ungültig oder zu groß."
    );
    Ok(frame)
}

pub struct Session {
    frame: Frame,
    task: Option<Task>,
    history: Vec<Value>,
    calls: HashSet<String>,
    pending: VecDeque<Action>,
    call_id: Option<String>,
    message: String,
    requests: u8,
    executed: usize,
}

impl Session {
    pub async fn preview(desktop: Arc<dyn Desktop>, window: String) -> Result<Self> {
        let frame = capture(desktop, window).await?;
        Ok(Self {
            frame,
            task: None,
            history: vec![],
            calls: HashSet::new(),
            pending: VecDeque::new(),
            call_id: None,
            message: String::new(),
            requests: 0,
            executed: 0,
        })
    }

    fn task(&self) -> Result<&Task> {
        self.task.as_ref().context("Der Auftrag fehlt.")
    }

    fn view(&self) -> View {
        let phase = match &self.task {
            None => "preview",
            Some(_) if self.pending.is_empty() => "done",
            Some(task) if task.control => "approval",
            Some(_) => "guide",
        };
        View {
            phase,
            frame: self.frame.clone(),
            ticket: None,
            action: self.pending.front().cloned(),
            message: self.message.clone(),
            requests: self.requests,
            executed: self.executed,
        }
    }

    async fn refresh(&mut self, desktop: Arc<dyn Desktop>) -> Result<()> {
        let next = capture(desktop, self.frame.target.id.clone()).await?;
        ensure!(
            next.target.id == self.frame.target.id
                && next.target.program == self.frame.target.program,
            "Das ausgewählte Fenster wurde gewechselt."
        );
        self.frame = next;
        Ok(())
    }

    /// Eine Freigabe verbraucht genau die nächste, bereits im Kern festgehaltene Aktion.
    /// Der Client kann keine Eingaben, Koordinaten oder fremden Bilder nachreichen.
    pub async fn advance(
        &mut self,
        desktop: Arc<dyn Desktop>,
        api: &Api<'_>,
        stop: &Stop,
        task: Option<Task>,
    ) -> Result<()> {
        stop.check()?;
        if let Some(task) = task {
            ensure!(
                self.task.is_none(),
                "Starte einen neuen Auftrag mit einer aktuellen Vorschau."
            );
            ensure!(
                !task.prompt.trim().is_empty() && task.prompt.chars().count() <= 2000,
                "Gib einen Auftrag mit bis zu 2.000 Zeichen ein."
            );
            ensure!(
                !task.control || self.frame.target.control,
                "Dieses Fenster unterstützt nur Hinweise."
            );
            self.history
                .push(api::first(&task.prompt, &self.frame.image));
            self.task = Some(task);
        } else {
            ensure!(
                self.task()?.control && self.frame.target.control,
                "Der Hinweis-Modus erlaubt keine Eingaben."
            );
            let action = self
                .pending
                .pop_front()
                .context("Es steht keine Eingabe aus.")?;
            action.validate(self.frame.width, self.frame.height)?;
            ensure!(
                !action.passive() && self.executed < MAX_INPUTS,
                "Aktionslimit erreicht."
            );
            let (driver, expected, guard) = (desktop.clone(), self.frame.clone(), stop.clone());
            tokio::task::spawn_blocking(move || {
                guard.check()?;
                driver.apply(&expected, &action, &guard)
            })
            .await
            .context("Eingabestatus unklar. Prüfe das Fenster.")??;
            self.executed += 1;
            stop.check()?;
            self.refresh(desktop.clone()).await?;
        }

        let mut passive = 0;
        loop {
            stop.check()?;
            while let Some(action) = self.pending.front() {
                action.validate(self.frame.width, self.frame.height)?;
                if !action.passive() {
                    return Ok(());
                }
                let wait = matches!(action, Action::Wait {});
                self.pending.pop_front();
                passive += 1;
                ensure!(
                    passive <= 3,
                    "Zu viele aufeinanderfolgende Bildschirmabfragen."
                );
                if wait {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                }
                stop.check()?;
                self.refresh(desktop.clone()).await?;
            }
            if let Some(id) = self.call_id.take() {
                self.history.push(api::observation(&id, &self.frame.image));
            }
            ensure!(
                self.requests < MAX_REQUESTS,
                "Die Grenze von zehn Modellaufrufen wurde erreicht."
            );
            self.requests += 1;
            stop.check()?;
            let response = api.request(self.task()?.model, &self.history).await?;
            let reply = api::parse(response, self.frame.width, self.frame.height)?;
            self.message = reply.message;
            let Some((id, actions)) = reply.call else {
                return Ok(());
            };
            ensure!(
                self.requests < MAX_REQUESTS,
                "Keine Eingabe ohne verbleibende Ergebnisprüfung. Das Modelllimit wurde erreicht."
            );
            ensure!(
                self.calls.insert(id.clone()),
                "Doppelte Aktionskennung. Mini hat angehalten."
            );
            ensure!(
                self.executed + actions.iter().filter(|a| !a.passive()).count() <= MAX_INPUTS,
                "Maximal zwölf Eingaben pro Auftrag."
            );
            self.history.extend(reply.output);
            self.pending = actions.into();
            self.call_id = Some(id);
        }
    }
}

#[derive(Default, Clone)]
pub struct Controller(Arc<Mutex<Option<Slot>>>);
struct Slot {
    id: String,
    stop: Stop,
    cancel: watch::Sender<bool>,
    waiting: Option<(String, Session)>,
}

impl Controller {
    pub fn expire(&self, id: String, mut stop: Stop) {
        let controller = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                _=stop.cancelled.changed()=>{},
                _=tokio::time::sleep_until(stop.deadline.into())=>controller.cancel(Some(&id)),
            }
        });
    }

    pub fn begin(&self, id: &str) -> Result<Stop> {
        ensure!(Uuid::parse_str(id).is_ok(), "Ungültige Sitzung.");
        let (cancel, cancelled) = watch::channel(false);
        let stop = Stop {
            deadline: Instant::now() + SESSION_LIMIT,
            cancelled,
        };
        let mut active = self.0.lock().unwrap();
        ensure!(
            active.as_ref().is_none_or(|s| s.id != id),
            "Die Sitzung ist bereits aktiv."
        );
        *active = Some(Slot {
            id: id.to_owned(),
            stop: stop.clone(),
            cancel,
            waiting: None,
        });
        Ok(stop)
    }

    pub fn cancel(&self, id: Option<&str>) {
        let mut active = self.0.lock().unwrap();
        if active
            .as_ref()
            .is_some_and(|s| id.is_none_or(|i| i == s.id))
        {
            if let Some(slot) = active.take() {
                slot.cancel.send_replace(true);
            }
        }
    }

    pub fn checkout(&self, id: &str, ticket: &str) -> Result<(Stop, Session)> {
        let mut active = self.0.lock().unwrap();
        let slot = active.as_mut().filter(|s| s.id == id).context(EXPIRED)?;
        slot.stop.check()?;
        ensure!(
            slot.waiting.as_ref().is_some_and(|(key, _)| key == ticket),
            "Diese Freigabe ist nicht mehr gültig."
        );
        let (_, session) = slot.waiting.take().context(EXPIRED)?;
        Ok((slot.stop.clone(), session))
    }

    pub fn publish(&self, id: &str, stop: &Stop, session: Session) -> Result<View> {
        let mut active = self.0.lock().unwrap();
        let slot = active
            .as_mut()
            .filter(|s| s.id == id)
            .ok_or_else(|| anyhow!(CANCELLED))?;
        stop.check()?;
        let mut view = session.view();
        if matches!(view.phase, "preview" | "approval") {
            let ticket = Uuid::new_v4().to_string();
            slot.waiting = Some((ticket.clone(), session));
            view.ticket = Some(ticket);
        } else {
            *active = None;
        }
        Ok(view)
    }
}
