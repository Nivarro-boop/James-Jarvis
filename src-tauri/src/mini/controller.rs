use super::*;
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
        if view.phase != Phase::Done {
            let ticket = Uuid::new_v4().to_string();
            slot.waiting = Some((ticket.clone(), session));
            view.ticket = Some(ticket);
        } else {
            *active = None;
        }
        Ok(view)
    }
}
