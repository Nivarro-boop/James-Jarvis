//! Eigene Tokio-Laufzeit für Hintergrund-Aufgaben. So hängt der Kern nicht an Tauri:
//! Die native Oberfläche nutzt sie direkt, die Tauri-App bekommt sie mit
//! `tauri::async_runtime::set` als ihre Laufzeit, damit beide Wege dieselbe Laufzeit teilen.

use std::future::Future;
use std::sync::OnceLock;
use tokio::runtime::{Handle, Runtime};
use tokio::task::JoinHandle;

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("james-rt")
            .build()
            .expect("Tokio-Laufzeit starten")
    })
}

/// Griff auf die Laufzeit, z. B. für `tauri::async_runtime::set`.
pub fn handle() -> Handle {
    runtime().handle().clone()
}

pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(future)
}

pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    runtime().spawn_blocking(work)
}

/// Wartet auf eine Aufgabe; nur außerhalb der Laufzeit aufrufen (Tests, eigene Threads).
#[allow(dead_code)]
pub fn block_on<F: Future>(future: F) -> F::Output {
    runtime().block_on(future)
}
