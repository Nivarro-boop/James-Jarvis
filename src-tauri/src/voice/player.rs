//! Wiedergabe über den Standard-Lautsprecher (WASAPI über rodio), unabhängig vom WebView.
//! Ein eigener Thread hält das Ausgabegerät nur, solange gesprochen wird; nach kurzer Stille wird es
//! geschlossen, damit ein neues Standardgerät (z. B. ein angestecktes Headset) beim nächsten Satz gilt.

use super::audio::{envelope, level_at, Pcm};
use std::collections::VecDeque;
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum PlaybackEvent {
    Error(String),
    Level(f32),
    Speaking(bool),
}

pub enum Cmd {
    Play {
        pcm: Pcm,
        epoch: u64,
    },
    Clear,
    /// Die Zahl wartender Sätze hat sich geändert: Zustand neu melden.
    Refresh,
}

pub struct Speaker {
    tx: Sender<Cmd>,
    speaking: Arc<AtomicBool>,
}

const TICK: Duration = Duration::from_millis(40);
const CLOSE_AFTER: Duration = Duration::from_secs(3);

impl Speaker {
    pub fn start(
        emit: impl Fn(PlaybackEvent) + Send + 'static,
        pending: Arc<AtomicUsize>,
        epoch: Arc<AtomicU64>,
    ) -> std::io::Result<Self> {
        let (tx, rx) = channel::<Cmd>();
        let speaking = Arc::new(AtomicBool::new(false));
        let flag = speaking.clone();
        std::thread::Builder::new()
            .name("james-lautsprecher".into())
            .spawn(move || {
                let mut device: Option<(rodio::MixerDeviceSink, rodio::Player)> = None;
                let mut levels: VecDeque<Vec<f32>> = VecDeque::new();
                let mut idle_since: Option<Instant> = None;
                let mut was_speaking = false;
                let mut last_level = -1.0f32;
                loop {
                    let playing = device.as_ref().is_some_and(|(_, p)| !p.empty());
                    let busy = playing || pending.load(Ordering::SeqCst) > 0;
                    let received = if busy {
                        rx.recv_timeout(TICK)
                    } else if device.is_some() {
                        rx.recv_timeout(Duration::from_millis(500))
                    } else {
                        rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    };
                    match received {
                        Ok(Cmd::Play { pcm, epoch: mine }) => {
                            if mine != epoch.load(Ordering::SeqCst) {
                                continue;
                            }
                            if device.is_none() {
                                match rodio::DeviceSinkBuilder::open_default_sink() {
                                    Ok(mut sink) => {
                                        sink.log_on_drop(false);
                                        let player = rodio::Player::connect_new(sink.mixer());
                                        device = Some((sink, player));
                                    }
                                    Err(e) => {
                                        emit(PlaybackEvent::Error(format!(
                                            "Kein Lautsprecher verfügbar: {e}"
                                        )));
                                        continue;
                                    }
                                }
                            }
                            let (Some(channels), Some(rate)) =
                                (NonZero::new(pcm.channels), NonZero::new(pcm.rate))
                            else {
                                continue;
                            };
                            if let Some((_, player)) = &device {
                                levels.push_back(envelope(&pcm.samples, pcm.rate, pcm.channels));
                                player.append(rodio::buffer::SamplesBuffer::new(
                                    channels,
                                    rate,
                                    pcm.samples,
                                ));
                                player.play();
                            }
                        }
                        Ok(Cmd::Clear) => {
                            if let Some((_, player)) = &device {
                                player.clear();
                                player.play();
                            }
                            levels.clear();
                        }
                        Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let mut level = 0.0;
                    if let Some((_, player)) = &device {
                        while levels.len() > player.len() {
                            levels.pop_front();
                        }
                        if !player.empty() {
                            if let Some(current) = levels.front() {
                                level = level_at(current, player.get_pos().as_secs_f32());
                            }
                        }
                    }
                    if (level - last_level).abs() > 0.02 || (level == 0.0 && last_level != 0.0) {
                        last_level = level;
                        emit(PlaybackEvent::Level(level));
                    }
                    let playing = device.as_ref().is_some_and(|(_, p)| !p.empty());
                    let speaking_now = playing || pending.load(Ordering::SeqCst) > 0;
                    if speaking_now != was_speaking {
                        was_speaking = speaking_now;
                        flag.store(speaking_now, Ordering::SeqCst);
                        emit(PlaybackEvent::Speaking(speaking_now));
                    }
                    if playing {
                        idle_since = None;
                    } else if device.is_some() {
                        let since = *idle_since.get_or_insert_with(Instant::now);
                        if since.elapsed() >= CLOSE_AFTER {
                            device = None;
                            levels.clear();
                            idle_since = None;
                        }
                    }
                }
            })?;
        Ok(Speaker { tx, speaking })
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn speaking(&self) -> bool {
        self.speaking.load(Ordering::SeqCst)
    }
}
