//! James Mini arbeitet im Prozess. Keine externen Anbieter, kein Chatverlauf.
mod action;
mod controller;
mod decision;
mod hints;
mod planner;
mod practice;
mod screen;
#[cfg(test)]
mod tests;

pub(crate) use action::Action;
use anyhow::{anyhow, bail, ensure, Context, Result};
pub use controller::Controller;
pub(crate) use decision::Brain;
use planner::{Pointer, Step};
pub(crate) use practice::{Practice, PRACTICE};
use screen::normalize;
pub(crate) use screen::{Point, Role, Screen, Source, Spot};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use uuid::Uuid;

const SESSION_LIMIT: Duration = Duration::from_secs(300);
const MAX_REQUESTS: u8 = 8;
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
    fn inspect(&self, frame: &Frame) -> Result<Screen>;
    fn point(&self, frame: &Frame, point: Point, stop: &Stop) -> Result<()>;
    fn apply(&self, expected: &Frame, action: &Action, stop: &Stop) -> Result<()>;
    fn navigate(&self, _frame: &Frame, _actions: &[Action], _stop: &Stop) -> Result<()> {
        bail!("Navigation wird hier nicht unterstützt.")
    }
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

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Guide,
    Probe,
    Drive,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    Plan {
        prompt: String,
        mode: Mode,
        pin: Option<Point>,
        assist: bool,
    },
    Pick {
        index: usize,
    },
    Approve {},
    Navigate {},
    Next {},
    Point {},
    Refresh {},
}

#[derive(Clone, Copy, Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Preview,
    Guide,
    Probe,
    Choose,
    Approval,
    Done,
}

#[derive(Clone, Serialize, Debug)]
pub struct View {
    phase: Phase,
    frame: Frame,
    ticket: Option<String>,
    action: Option<Action>,
    message: String,
    requests: u8,
    executed: usize,
    plan: Vec<String>,
    index: usize,
    spots: Vec<Spot>,
    model: Option<String>,
    changed: bool,
    navigation: bool,
}

pub struct Session {
    desktop: Arc<dyn Desktop>,
    view: View,
    mode: Mode,
    steps: Vec<Step>,
    pin: Option<Point>,
    history: Vec<String>,
    revisit: bool,
    assist: bool,
}

impl Session {
    pub async fn preview(
        desktop: Arc<dyn Desktop>,
        window: String,
        model: Option<String>,
    ) -> Result<Self> {
        let frame = capture(desktop.clone(), window).await?;
        Ok(Self {
            desktop,
            mode: Mode::Guide,
            steps: vec![],
            pin: None,
            history: vec![],
            revisit: false,
            assist: false,
            view: View {
                frame,
                phase: Phase::Preview,
                action: None,
                message: String::new(),
                ticket: None,
                requests: 0,
                executed: 0,
                plan: vec![],
                index: 0,
                spots: vec![],
                model,
                changed: true,
                navigation: false,
            },
        })
    }

    pub fn is_practice(&self) -> bool {
        self.view.frame.target.id == PRACTICE
    }

    // Nur ein vollständig bekannter, vom Nutzer geschriebener Navigationsplan.
    // Keine Modellvorschläge, frei gewählten Koordinaten oder späteren Ziele.
    fn navigation(&self) -> Option<Vec<Action>> {
        let v = &self.view;
        if self.mode != Mode::Drive
            || v.phase != Phase::Approval
            || v.index != 0
            || !v.frame.target.control
            || v.executed != 0
            || self.pin.is_some()
            || !(2..=MAX_INPUTS).contains(&self.steps.len())
        {
            return None;
        }
        let actions = self
            .steps
            .iter()
            .map(|step| match step {
                Step::Scroll(_) | Step::Key(_) => step.direct(v.frame.width, v.frame.height, None),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        (actions.first() == v.action.as_ref()).then_some(actions)
    }

    fn view(&self) -> View {
        let mut view = self.view.clone();
        view.navigation = self.navigation().is_some();
        if !view.changed {
            view.frame.image.clear();
        }
        view
    }

    async fn refresh(&mut self, desktop: Arc<dyn Desktop>) -> Result<()> {
        let next = capture(desktop, self.view.frame.target.id.clone()).await?;
        ensure!(
            next.target.id == self.view.frame.target.id
                && next.target.program == self.view.frame.target.program,
            "Das ausgewählte Fenster wurde gewechselt."
        );
        self.view.changed = next.image != self.view.frame.image;
        self.view.frame = next;
        Ok(())
    }

    fn propose(&mut self, action: Action, show_only: bool) -> Result<()> {
        let f = &self.view.frame;
        action.validate(f.width, f.height)?;
        self.view.action = Some(action);
        self.view.phase = match self.mode {
            Mode::Probe => Phase::Probe,
            Mode::Drive if !show_only && f.target.control => Phase::Approval,
            _ => Phase::Guide,
        };
        Ok(())
    }

    fn locate(&mut self, kind: Pointer, spot: Spot) -> Result<()> {
        let action = kind.action(&spot);
        self.view.message = spot.label.clone();
        self.view.spots = vec![spot];
        self.propose(action, kind == Pointer::Show)
    }

    fn hint(&mut self, mut spots: Vec<Spot>) -> Result<()> {
        if spots.len() == 1 {
            let spot = spots.remove(0);
            let f = &self.view.frame;
            let message = hints::describe(&spot, f.width, f.height);
            self.locate(Pointer::Show, spot)?;
            self.view.message = message;
        } else {
            self.view.phase = Phase::Choose;
            self.view.message =
                "Mehrere passende Stellen gefunden. Welche möchtest du sehen?".into();
            self.view.spots = spots;
        }
        Ok(())
    }

    fn finish_text(&mut self, message: String) {
        self.view.message = message;
        self.view.phase = if self.mode == Mode::Probe {
            Phase::Probe
        } else if self.view.index + 1 < self.steps.len() {
            Phase::Guide
        } else {
            Phase::Done
        };
    }

    async fn plan_step(
        &mut self,
        desktop: Arc<dyn Desktop>,
        brain: Option<&dyn Brain>,
        stop: &Stop,
    ) -> Result<()> {
        stop.check()?;
        self.view.spots.clear();
        self.view.action = None;
        self.revisit = false;
        let Some(step) = self.steps.get(self.view.index).cloned() else {
            let message = if self.view.executed == 0 {
                "Alle Hinweise durchgesehen."
            } else if self.is_practice() {
                "Übung abgeschlossen. Alle Änderungen bleiben im Übungsfenster."
            } else if self.view.changed {
                "Eingabe ausgeführt. Vergleiche das Ergebnis im aktuellen Fensterbild."
            } else {
                "Eingabe gesendet. Das Bild ist unverändert. Prüfe das Ergebnis, bevor du fortfährst."
            };
            self.finish_text(message.into());
            return Ok(());
        };
        let (w, h) = (self.view.frame.width, self.view.frame.height);
        let pin = if self.view.index == 0 { self.pin } else { None };
        if let Some(action) = step.direct(w, h, pin) {
            self.view.message = step.title();
            return self.propose(action, false);
        }
        if let Step::Point(kind, ref label) = step {
            if label.is_empty() {
                return self.locate(
                    kind,
                    Spot::pin(
                        pin.context("Klicke zuerst auf die gewünschte Stelle in der Vorschau.")?,
                    ),
                );
            }
        }
        // Nur bei Bedarf OCR und barrierefreie Beschriftungen lesen, nie beim Live-Aktualisieren.
        let frame = self.view.frame.clone();
        let mut screen = tokio::time::timeout(
            Duration::from_secs(8),
            tokio::task::spawn_blocking(move || desktop.inspect(&frame)),
        )
        .await
        .context("Die Fenstererkennung dauerte zu lange.")?
        .context("Fenstererkennung unterbrochen.")??;
        stop.check()?;
        screen.spots.retain(|s| s.visible(w, h));
        match step {
            Step::Point(kind, label) => {
                let mut hits = screen.matches(&label);
                if hits.is_empty() && kind == Pointer::Show {
                    let targets = hints::targets(&screen, &label, true);
                    if !targets.is_empty() {
                        return self.hint(targets);
                    }
                }
                if hits.is_empty() {
                    self.view.phase = if self.mode == Mode::Probe {
                        Phase::Probe
                    } else {
                        Phase::Done
                    };
                    self.view.message = format!("„{label}“ ist nicht sichtbar. Markiere die Stelle in einem neuen Auftrag oder öffne zuerst das passende Menü.");
                } else if hits.len() == 1
                    && (kind == Pointer::Show || normalize(&hits[0].label) == normalize(&label))
                {
                    return self.locate(kind, hits.remove(0));
                } else {
                    self.view.phase = Phase::Choose;
                    self.view.message = format!("Welches Ziel für „{label}“ meinst du?");
                    self.view.spots = hits;
                }
            }
            Step::Overview => {
                self.view.spots = screen.numbered().into_iter().take(12).cloned().collect();
                if self.view.spots.is_empty() {
                    self.finish_text(
                        "Keine Beschriftungen erkannt. Markiere eine Stelle im Bild.".into(),
                    );
                } else {
                    self.view.phase = Phase::Choose;
                    self.view.message = "Wähle eine Nummer, um die Stelle zu zeigen.".to_string();
                }
            }
            Step::Read => {
                let text = screen.text();
                self.finish_text(if text.is_empty() {
                    "Kein Text erkannt. Prüfe die installierten Windows-Sprachpakete.".into()
                } else {
                    text
                });
            }
            Step::Ask(goal) => {
                let question = hints::question(&goal);
                if question {
                    let targets = hints::targets(&screen, &goal, false);
                    if !targets.is_empty() {
                        return self.hint(targets);
                    }
                }
                let mut hits = screen.matches(&goal);
                if hits.len() == 1 && normalize(&hits[0].label) == normalize(&goal) {
                    return self.locate(Pointer::Show, hits.remove(0));
                }
                let Some(brain) = brain.filter(|_| self.assist) else {
                    if !hits.is_empty() {
                        self.view.spots = hits;
                        self.view.phase = Phase::Choose;
                        self.view.message = "Gefundene Stellen · zum Zeigen auswählen".into();
                    } else {
                        self.finish_text("Versuche „Übersicht“, „Zeige …“, „Tippe …“ oder „Scrolle nach unten“. Für freie Fragen brauchst du ein installiertes lokales GGUF-Modell.".into());
                    }
                    return Ok(());
                };
                ensure!(
                    self.view.requests < MAX_REQUESTS,
                    "Die Grenze von acht KI-Schritten wurde erreicht."
                );
                self.view.requests += 1;
                let suggestion = tokio::time::timeout(Duration::from_secs(75), async {
                    if question {
                        decision::answer(brain, &goal, &screen).await
                    } else {
                        decision::decide(brain, &goal, &screen, &self.history, (w, h)).await
                    }
                })
                .await
                .context("Die lokale KI brauchte zu lange. Versuche einen direkten Befehl.")??;
                if let Some(action) = suggestion.action {
                    if self.history.last() == Some(&format!("{action:?}")) && !self.view.changed {
                        self.finish_text(
                            "Das Bild ist unverändert. Der letzte Schritt wird nicht wiederholt."
                                .into(),
                        );
                        return Ok(());
                    }
                    self.view.message = suggestion.message;
                    self.view.spots = suggestion.spot.into_iter().collect();
                    self.revisit = suggestion.more;
                    return self.propose(action, !suggestion.more);
                }
                self.finish_text(suggestion.message);
            }
            _ => bail!("Unbekannter Schritt."),
        }
        Ok(())
    }

    pub async fn advance(
        &mut self,
        brain: Option<&dyn Brain>,
        stop: &Stop,
        task: Task,
    ) -> Result<()> {
        stop.check()?;
        let desktop = self.desktop.clone();
        self.view.changed = false;
        match task {
            Task::Plan {
                prompt,
                mode,
                pin,
                assist,
            } => {
                ensure!(
                    self.view.phase == Phase::Preview,
                    "Öffne eine neue Vorschau."
                );
                let f = &self.view.frame;
                ensure!(
                    mode != Mode::Drive || f.target.control,
                    "Dieses Fenster unterstützt nur Hinweise."
                );
                ensure!(
                    pin.is_none_or(|p| p.x < f.width && p.y < f.height),
                    "Die Markierung liegt außerhalb des Bildes."
                );
                self.pin = pin;
                self.mode = mode;
                self.assist = assist && self.view.model.is_some();
                self.steps = planner::parse(&prompt)?;
                self.view.plan = self.steps.iter().map(Step::title).collect();
            }
            Task::Refresh {} => {
                ensure!(
                    self.view.phase == Phase::Preview,
                    "Aktualisieren nur vor einem Auftrag."
                );
                return self.refresh(desktop).await;
            }
            Task::Pick { index } => {
                ensure!(self.view.phase == Phase::Choose, "Keine Auswahl offen.");
                let spot = self
                    .view
                    .spots
                    .get(index)
                    .context("Ungültige Auswahl.")?
                    .clone();
                let kind = match self.steps[self.view.index] {
                    Step::Point(kind, _) => kind,
                    _ => Pointer::Show,
                };
                return self.locate(kind, spot);
            }
            Task::Point {} => {
                let (x, y) = self
                    .view
                    .action
                    .as_ref()
                    .and_then(Action::point)
                    .context("Kein Ziel zum Zeigen.")?;
                let (frame, guard) = (self.view.frame.clone(), stop.clone());
                return tokio::task::spawn_blocking(move || {
                    desktop.point(&frame, Point { x, y }, &guard)
                })
                .await
                .context("Markierung beendet.")?;
            }
            Task::Navigate {} => {
                let actions = self
                    .navigation()
                    .context("Nur reine Navigationsfolgen sind gemeinsam freigebbar.")?;
                let (driver, expected, guard) =
                    (desktop.clone(), self.view.frame.clone(), stop.clone());
                tokio::task::spawn_blocking(move || {
                    guard.check()?;
                    driver.navigate(&expected, &actions, &guard)
                })
                .await
                .context("Navigation unterbrochen. Prüfe das Fenster.")??;
                self.view.executed = self.steps.len();
                self.view.index = self.steps.len();
                stop.check()?;
                self.refresh(desktop.clone()).await?;
            }
            Task::Approve {} | Task::Next {} => {
                let action = self.view.action.clone();
                if matches!(task, Task::Approve {}) {
                    ensure!(
                        self.view.phase == Phase::Approval
                            && self.mode == Mode::Drive
                            && self.view.frame.target.control,
                        "Keine Eingabe freigegeben."
                    );
                    ensure!(
                        self.view.executed < MAX_INPUTS,
                        "Maximal zwölf Eingaben pro Auftrag."
                    );
                    let approved = action.clone().context("Kein offener Schritt.")?;
                    let (driver, expected, guard) =
                        (desktop.clone(), self.view.frame.clone(), stop.clone());
                    tokio::task::spawn_blocking(move || {
                        guard.check()?;
                        driver.apply(&expected, &approved, &guard)
                    })
                    .await
                    .context("Eingabestatus unklar. Prüfe das Fenster.")??;
                    self.view.executed += 1;
                } else {
                    ensure!(
                        self.view.phase == Phase::Guide,
                        "Kein manueller Schritt offen."
                    );
                }
                if let Some(action) = action {
                    self.history.push(format!("{action:?}"));
                }
                if !self.revisit {
                    self.view.index += 1;
                }
                stop.check()?;
                self.refresh(desktop.clone()).await?;
            }
        }
        self.plan_step(desktop, brain, stop).await
    }
}
