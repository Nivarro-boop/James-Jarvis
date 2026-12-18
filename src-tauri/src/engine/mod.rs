//! Eingebaute KI-Engine: GGUF-Modelle laufen direkt in James (llama.cpp über `llama-cpp-2`).
//! Kein Ollama, kein Server, kein Fenster. Das Modell lädt erst bei der ersten Frage und wird
//! nach einer Pause wieder freigegeben, damit Arbeits- und Grafikspeicher frei bleiben.
//! Die Grafikkarte übernimmt so viele Schichten, wie sicher hineinpassen; der Rest rechnet
//! auf dem Prozessor.
//!
//! Ein eigener Thread besitzt Modell und Kontext; Aufträge kommen über einen Kanal. So kann der
//! Kontext (mit dem schon gelesenen Prompt) zwischen den Runden einer Antwort erhalten bleiben.

pub mod files;
pub mod template;
pub mod toolcall;

use crate::local_llm::MemoryMode;
use llama_cpp_2::context::params::{KvCacheType, LlamaContextParams};
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::{LlamaModelParams, LLAMA_CPP_MAX_DEVICES};
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::{LlamaStateSeqFlags, SeqState};
use serde::Serialize;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// James' Standardmodell: Qwen 3.5 2B, auf 4 Bit komprimiert (rund 1,3 GB).
pub const STANDARD_FILE: &str = "Qwen3.5-2B-Q4_K_M.gguf";

/// Ordner der Modelle: `%LOCALAPPDATA%\James\models`.
pub fn models_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("James")
        .join("models")
}

/// Nur einfache Dateinamen von GGUF-Dateien, nie Pfade.
pub fn valid_file_name(name: &str) -> bool {
    name.ends_with(".gguf")
        && name.len() <= 200
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn model_path(file: &str) -> Option<PathBuf> {
    valid_file_name(file).then(|| models_dir().join(file))
}

/// Ein Stück der Antwort aus dem Engine-Thread.
#[derive(Debug)]
pub enum Event {
    /// Der Prompt ist gelesen; ab jetzt kommen Tokens.
    Started {
        prompt_tokens: usize,
    },
    Text(String),
    Done,
    Error(String),
}

/// Ein Auftrag an die Engine.
pub struct Job {
    pub path: PathBuf,
    pub mode: MemoryMode,
    pub prompt: String,
    /// Wo im Prompt gleichbleibende Anfänge enden (Bytes), siehe `template::stable_prefixes`.
    pub stable: Vec<usize>,
    /// Nur lesen und aufheben, nichts antworten (Vorwärmen beim Tippen).
    pub prefill_only: bool,
    pub stop: Arc<AtomicBool>,
    pub events: tokio::sync::mpsc::UnboundedSender<Event>,
}

/// Was gerade geladen ist, für das Modelle-Fenster.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Loaded {
    pub file: String,
    pub size: u64,
    pub context: u32,
    /// Wie viele Schichten auf der Grafikkarte rechnen (0 = nur Prozessor).
    pub gpu_layers: u32,
    /// Wie viele Schichten das Modell insgesamt hat (samt Ausgabeschicht).
    pub layers: u32,
}

enum Command {
    Run(Job),
    Unload,
}

struct Engine {
    sender: Mutex<mpsc::Sender<Command>>,
    loaded: Arc<Mutex<Option<Loaded>>>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

fn engine() -> &'static Engine {
    ENGINE.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        let loaded = Arc::new(Mutex::new(None));
        let shared = loaded.clone();
        std::thread::Builder::new()
            .name("james-engine".into())
            .spawn(move || worker(receiver, shared))
            .expect("Engine-Thread konnte nicht starten");
        Engine {
            sender: Mutex::new(sender),
            loaded,
        }
    })
}

/// Reiht einen Auftrag ein. Antworten kommen über `job.events`.
pub fn submit(job: Job) -> Result<(), String> {
    engine()
        .sender
        .lock()
        .unwrap()
        .send(Command::Run(job))
        .map_err(|_| "Die eingebaute KI-Engine läuft nicht mehr. Bitte James neu starten.".into())
}

/// Gibt das Modell sofort frei.
pub fn unload() {
    if let Some(engine) = ENGINE.get() {
        let _ = engine.sender.lock().unwrap().send(Command::Unload);
    }
}

/// Das geladene Modell, falls eines im Speicher ist. Startet die Engine nicht.
pub fn loaded() -> Option<Loaded> {
    ENGINE.get().and_then(|e| e.loaded.lock().unwrap().clone())
}

/// Wie lange ein Modell nach der letzten Antwort im Speicher bleibt.
fn idle_time(mode: MemoryMode) -> Duration {
    match mode {
        MemoryMode::Normal => Duration::from_secs(5 * 60),
        MemoryMode::Spar => Duration::from_secs(3 * 60),
        MemoryMode::Extra => Duration::from_secs(60),
    }
}

/// Rechenkerne für die Antwort: drei Viertel der echten Kerne, damit der PC bedienbar bleibt.
fn threads() -> i32 {
    crate::priority::compute_threads() as i32
}

/// Liegt neben `dir` ein Rechenbaustein von llama.cpp (`ggml-cpu-*.dll`)?
fn has_cpu_backend(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            name.starts_with("ggml-cpu") && name.ends_with(".dll")
        })
    })
}

/// Lädt die Rechenbausteine von llama.cpp: je Befehlssatz (SSE bis AVX-512) eine DLL neben James.exe,
/// in der Entwicklung aus dem Build-Ordner. ggml nimmt den schnellsten, den der Prozessor beherrscht.
fn load_backends() {
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .filter(|dir| dir.to_str().is_some() && has_cpu_backend(dir));
    match beside_exe {
        Some(dir) => llama_cpp_2::llama_backend::load_backends_from_path(&dir),
        None => llama_cpp_2::llama_backend::load_backends(),
    }
}

fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            load_backends();
            let mut backend = LlamaBackend::init().map_err(|e| e.to_string())?;
            backend.void_logs();
            Ok(backend)
        })
        .as_ref()
        .map_err(|e| format!("Die KI-Engine startet nicht: {e}"))
}

/// Rechnet die Engine auf einer Grafikkarte? Das gilt nur, wenn ein passendes Gerät (Vulkan)
/// gefunden wurde; sonst übernimmt der Prozessor.
pub fn gpu_available() -> bool {
    backend().is_ok_and(|backend| backend.supports_gpu_offload())
}

fn worker(receiver: mpsc::Receiver<Command>, loaded: Arc<Mutex<Option<Loaded>>>) {
    let mut pending: Option<Job> = None;
    loop {
        let job = match pending.take() {
            Some(job) => job,
            None => match receiver.recv() {
                Ok(Command::Run(job)) => job,
                Ok(Command::Unload) => continue,
                Err(_) => return,
            },
        };
        let backend = match backend() {
            Ok(backend) => backend,
            Err(e) => {
                let _ = job.events.send(Event::Error(e));
                continue;
            }
        };
        let path = job.path.clone();
        let loading = crate::priority::background();
        let fitted_mode = job.mode;
        let (model, gpu_layers) = match load_model(backend, &path, fitted_mode) {
            Ok(model) => model,
            Err(e) => {
                let _ = job.events.send(Event::Error(e));
                continue;
            }
        };
        drop(loading);
        let mut session: Option<Session> = None;
        let mut idle = idle_time(job.mode);
        let mut next = Some(job);
        loop {
            let job = match next.take() {
                Some(job) => job,
                None => match receiver.recv_timeout(idle) {
                    Ok(Command::Run(job)) => job,
                    Ok(Command::Unload) | Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };
            if job.path != path || job.mode != fitted_mode {
                pending = Some(job);
                break;
            }
            idle = idle_time(job.mode);
            // Während der Rechnung bleibt der übrige PC bevorzugt.
            let _computing = crate::priority::background();
            if session.is_none() {
                match Session::new(&model, backend, job.mode, &path) {
                    Ok(s) => session = Some(s),
                    Err(e) => {
                        let _ = job.events.send(Event::Error(e));
                        continue;
                    }
                }
            }
            let s = session.as_mut().unwrap();
            let layers = model.n_layer() + 1;
            *loaded.lock().unwrap() = Some(Loaded {
                file: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                size: model.size(),
                context: s.ctx.n_ctx(),
                gpu_layers: gpu_layers.min(layers),
                layers,
            });
            let result = s.run(&model, &job);
            match result {
                Ok(()) => {
                    let _ = job.events.send(Event::Done);
                }
                Err(e) => {
                    // Nach einem Fehler neu anfangen: Der Kontext ist dann in einem unklaren Zustand.
                    session = None;
                    let _ = job.events.send(Event::Error(e));
                }
            }
        }
        drop(session);
        drop(model);
        *loaded.lock().unwrap() = None;
    }
}

fn load_model(
    backend: &LlamaBackend,
    path: &Path,
    mode: MemoryMode,
) -> Result<(LlamaModel, u32), String> {
    if !path.is_file() {
        return Err(format!(
            "Das Modell „{}“ ist nicht auf diesem PC. Öffne „Modelle“ und lade es.",
            path.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
        ));
    }
    // Die Grafikkarte übernimmt so viele Schichten, wie sicher in ihren Speicher passen.
    // Das erledigt llama.cpp selbst (`fit_params`); es achtet dabei auch auf den
    // Arbeitsspeicher. Große Modelle werden so nicht abgelehnt, nur weil sie allein nicht
    // in den RAM passen.
    let mut params = LlamaModelParams::default();
    let mut fitted = false;
    if let Ok(path_c) = CString::new(path.to_string_lossy().as_bytes()) {
        let mut cparams = context_params(mode, cache_type(mode));
        let mut margins = [WORK_MEMORY as usize; LLAMA_CPP_MAX_DEVICES];
        fitted = std::pin::Pin::new(&mut params)
            .fit_params(
                &path_c,
                &mut cparams,
                &mut margins,
                mode.context(),
                llama_cpp_sys_2::GGML_LOG_LEVEL_ERROR,
            )
            .is_ok();
    }
    if !fitted {
        // Ohne Grafikbeschleunigung muss das Modell komplett in den Arbeitsspeicher passen;
        // sonst lagert Windows dauerhaft aus und der PC friert ein.
        check_memory(path)?;
        params = params.with_n_gpu_layers(0);
    }
    let model = LlamaModel::load_from_file(backend, path, &params)
        .map_err(|e| format!("Das Modell ließ sich nicht laden: {e}"))?;
    // -1 heißt bei llama.cpp „alle Schichten“; die Ausgabeschicht zählt mit.
    let layers = model.n_layer() + 1;
    let gpu_layers = match params.n_gpu_layers() {
        n if n < 0 => layers,
        n => (n as u32).min(layers),
    };
    Ok((model, gpu_layers))
}

/// Platz für Kontext und Rechenpuffer zusätzlich zum Modell.
const WORK_MEMORY: u64 = 768 * 1024 * 1024;

/// Lädt kein Modell, das nicht in den freien Arbeitsspeicher passt: Sonst lagert Windows
/// ständig aus und der PC friert ein.
fn check_memory(path: &Path) -> Result<(), String> {
    let (Some(dir), Some(file)) = (path.parent(), path.file_name()) else {
        return Ok(());
    };
    let size: u64 = files::parts_of(dir, &file.to_string_lossy())
        .iter()
        .filter_map(|part| std::fs::metadata(part).ok())
        .map(|meta| meta.len())
        .sum();
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    memory_verdict(size, system.available_memory(), system.total_memory())
}

fn memory_verdict(size: u64, available: u64, total: u64) -> Result<(), String> {
    let need = size + WORK_MEMORY;
    if available == 0 || need <= available {
        return Ok(());
    }
    let gb = |bytes: u64| format!("{:.1}", bytes as f64 / 1e9).replace('.', ",");
    Err(if need > total {
        format!(
            "Dieses Modell braucht rund {} GB Arbeitsspeicher, der PC hat nur {} GB. Nimm ein kleineres Modell oder komprimiere es unter „Modelle“.",
            gb(need),
            gb(total)
        )
    } else {
        format!(
            "Zu wenig freier Arbeitsspeicher: Das Modell braucht rund {} GB, frei sind {} GB. Schließe andere Programme oder nimm ein kleineres Modell.",
            gb(need),
            gb(available)
        )
    })
}

/// Chatvorlage eines Modells, direkt aus der Datei gelesen und zwischengespeichert.
pub fn template_for(path: &Path) -> Result<String, String> {
    static CACHE: OnceLock<Mutex<Vec<(PathBuf, String)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Some((_, t)) = cache.lock().unwrap().iter().find(|(p, _)| p == path) {
        return Ok(t.clone());
    }
    let template = read_template(path)?;
    cache
        .lock()
        .unwrap()
        .push((path.to_path_buf(), template.clone()));
    Ok(template)
}

/// Liest `tokenizer.chat_template` direkt aus dem GGUF-Kopf, ohne die Gewichte zu laden.
fn read_template(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| {
        format!(
            "Das Modell „{}“ ist nicht auf diesem PC. Öffne „Modelle“ und lade es.",
            path.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
        )
    })?;
    let mut reader = std::io::BufReader::new(file);
    let mut head = vec![0u8; 24];
    reader.read_exact(&mut head).map_err(|e| e.to_string())?;
    if &head[..4] != b"GGUF" {
        return Err("Die Modelldatei ist keine GGUF-Datei.".into());
    }
    let count = u64::from_le_bytes(head[16..24].try_into().unwrap());
    for _ in 0..count.min(100_000) {
        let key = read_string(&mut reader)?;
        let kind = read_u32(&mut reader)?;
        if key == "tokenizer.chat_template" && kind == 8 {
            return read_string(&mut reader);
        }
        skip_value(&mut reader, kind)?;
    }
    Ok(template::CHATML.to_string())
}

fn read_u32(r: &mut impl std::io::Read) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(r: &mut impl std::io::Read) -> Result<u64, String> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u64::from_le_bytes(b))
}

fn read_string(r: &mut impl std::io::Read) -> Result<String, String> {
    let len = read_u64(r)?;
    if len > 64 * 1024 * 1024 {
        return Err("Die Modelldatei ist beschädigt.".into());
    }
    let mut b = vec![0u8; len as usize];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

fn skip_value(r: &mut impl std::io::Read, kind: u32) -> Result<(), String> {
    let size = match kind {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4..=6 => 4,
        10..=12 => 8,
        8 => {
            read_string(r)?;
            return Ok(());
        }
        9 => {
            let inner = read_u32(r)?;
            let n = read_u64(r)?;
            for _ in 0..n {
                skip_value(r, inner)?;
            }
            return Ok(());
        }
        _ => return Err("Die Modelldatei hat einen unbekannten Eintrag.".into()),
    };
    let mut b = vec![0u8; size];
    r.read_exact(&mut b).map_err(|e| e.to_string())
}

/// Ein Kontext samt den Tokens, die schon darin stehen.
struct Session<'m> {
    ctx: llama_cpp_2::context::LlamaContext<'m>,
    cached: Vec<LlamaToken>,
    // Nur stabile Präfixe der aktuellen Sitzung, keine Gesprächsrunden.
    prefix_tokens: Vec<(String, Vec<LlamaToken>)>,
    mode: MemoryMode,
    /// Dateiname des Modells, für den Zwischenspeicher auf der Festplatte.
    file: String,
    /// Modelle mit rekurrentem Zustand (Qwen 3.5) können nicht einfach ein Stück zurück.
    /// Für sie merkt sich die Sitzung Zwischenstände: (Anzahl gelesener Tokens, Zustand).
    checkpoints: Option<Vec<(usize, SeqState)>>,
}

/// Abstand des Zwischenstands vom Prompt-Ende: Die nächste Runde beginnt fast immer gleich.
const CHECKPOINT_MARGIN: usize = 4;
const MAX_CHECKPOINTS: usize = 3;
/// Größter Anfang, der auf die Festplatte darf. Große Modelle ohne rekurrenten Zustand
/// brauchen dafür sonst Gigabytes.
const MAX_PREFIX_FILE: usize = 256 * 1024 * 1024;

/// Die Tokens am Anfang einer gespeicherten Datei, ohne den Zustand zu laden.
/// Aufbau wie bei `llama_state_seq_save_file`: Kennung, Version, Anzahl, Tokens.
fn stored_tokens(path: &Path) -> Option<Vec<LlamaToken>> {
    use std::io::Read;
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut word = [0u8; 4];
    let mut next = |file: &mut std::io::BufReader<std::fs::File>| -> Option<u32> {
        file.read_exact(&mut word).ok()?;
        Some(u32::from_le_bytes(word))
    };
    let (_magic, _version, count) = (next(&mut file)?, next(&mut file)?, next(&mut file)?);
    if count as usize > 1 << 20 {
        return None;
    }
    (0..count)
        .map(|_| next(&mut file).map(|t| LlamaToken::new(t as i32)))
        .collect()
}

/// Ordner für gelesene Prompt-Anfänge: `…\James\models\cache`.
fn prefix_file(file: &str, mode: MemoryMode, index: usize) -> PathBuf {
    models_dir()
        .join("cache")
        .join(format!("{file}.{mode:?}.{index}.state").to_lowercase())
}

const BATCH: usize = 512;

/// Gesprächsspeicher je Sparmodus: ungepackt, halb (Q8) oder ein Viertel (Q4).
fn cache_type(mode: MemoryMode) -> KvCacheType {
    match mode {
        MemoryMode::Normal => KvCacheType::F16,
        MemoryMode::Spar => KvCacheType::Q8_0,
        MemoryMode::Extra => KvCacheType::Q4_0,
    }
}

/// Einstellungen für den Gesprächsspeicher; auch beim Abschätzen des Grafikspeichers benutzt.
fn context_params(mode: MemoryMode, kv: KvCacheType) -> LlamaContextParams {
    LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(mode.context()))
        .with_n_batch(BATCH as u32)
        .with_n_ubatch(BATCH as u32)
        .with_n_threads(threads())
        .with_n_threads_batch(threads())
        .with_type_k(kv)
        .with_type_v(kv)
}

impl<'m> Session<'m> {
    fn new(
        model: &'m LlamaModel,
        backend: &LlamaBackend,
        mode: MemoryMode,
        path: &Path,
    ) -> Result<Self, String> {
        // Sparmodi komprimieren den Gesprächsspeicher; geht das nicht, ungepackt weiter.
        let kv = cache_type(mode);
        let ctx = model
            .new_context(backend, context_params(mode, kv))
            .or_else(|e| match kv {
                KvCacheType::F16 => Err(e),
                _ => model.new_context(backend, context_params(mode, KvCacheType::F16)),
            })
            .map_err(|e| format!("Zu wenig Speicher für das Modell: {e}"))?;
        Ok(Self {
            ctx,
            cached: Vec::new(),
            prefix_tokens: Vec::new(),
            mode,
            file: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            checkpoints: (model.is_recurrent() || model.is_hybrid()).then(Vec::new),
        })
    }

    /// Geht auf `keep` gelesene Tokens zurück. Liefert, wie viele wirklich stehen bleiben.
    fn rewind(&mut self, keep: usize) -> usize {
        if keep >= self.cached.len() {
            return keep;
        }
        if let Some(points) = &mut self.checkpoints {
            points.retain(|(n, _)| *n <= keep);
        }
        if self
            .ctx
            .clear_kv_cache_seq(Some(0), Some(keep as u32), None)
            .unwrap_or(false)
        {
            return keep;
        }
        // Rekurrenter Zustand: zum letzten passenden Zwischenstand, dann den Rest dahinter löschen.
        while let Some((n, state)) = self.checkpoints.as_ref().and_then(|p| p.last()) {
            let n = *n;
            let restored = self.ctx.state_seq_set(state, 0).is_ok()
                && self
                    .ctx
                    .clear_kv_cache_seq(Some(0), Some(n as u32), None)
                    .unwrap_or(false);
            if restored {
                return n;
            }
            self.checkpoints.as_mut().map(Vec::pop);
        }
        self.ctx.clear_kv_cache();
        0
    }

    /// Lädt einen gespeicherten Anfang, wenn der Prompt genau so beginnt. Liefert seine Länge.
    fn load_prefix(&mut self, index: usize, tokens: &[LlamaToken]) -> Option<usize> {
        let path = prefix_file(&self.file, self.mode, index);
        let stored = stored_tokens(&path)?;
        if stored.is_empty() || stored.len() <= self.cached.len() || !tokens.starts_with(&stored) {
            return None;
        }
        self.ctx.clear_kv_cache();
        self.cached.clear();
        if let Some(points) = &mut self.checkpoints {
            points.clear();
        }
        let loaded = self
            .ctx
            .state_seq_load_file(&path, 0, tokens.len())
            .ok()
            .map(|(loaded, _)| loaded)
            .filter(|loaded| *loaded == stored);
        match loaded {
            Some(stored) => {
                let n = stored.len();
                self.cached = stored;
                self.save_checkpoint(n);
                Some(n)
            }
            None => {
                self.ctx.clear_kv_cache();
                None
            }
        }
    }

    /// Hebt einen gelesenen Anfang auf der Festplatte auf (ersetzt den alten).
    fn save_prefix(&self, index: usize, tokens: &[LlamaToken]) {
        let size = self
            .ctx
            .state_seq_get_size_ext(0, LlamaStateSeqFlags::empty());
        if size == 0 || size > MAX_PREFIX_FILE {
            return;
        }
        let path = prefix_file(&self.file, self.mode, index);
        let Some(dir) = path.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        // Erst fertig schreiben, dann umbenennen: Ein Abbruch hinterlässt keine halbe Datei.
        let part = path.with_extension("part");
        if self.ctx.state_seq_save_file(&part, 0, tokens).is_ok() {
            let _ = std::fs::rename(&part, &path);
        } else {
            let _ = std::fs::remove_file(&part);
        }
    }

    fn save_checkpoint(&mut self, at: usize) {
        let Some(points) = &mut self.checkpoints else {
            return;
        };
        if let Ok(state) = self.ctx.state_seq_get(0, LlamaStateSeqFlags::PARTIAL_ONLY) {
            points.retain(|(n, _)| *n < at);
            points.push((at, state));
            if points.len() > MAX_CHECKPOINTS {
                points.remove(0);
            }
        }
    }

    fn run(&mut self, model: &LlamaModel, job: &Job) -> Result<(), String> {
        let tokens = model.vocab().tokenize(job.prompt.as_bytes(), false, true);
        let limit = self.mode.context() as usize;
        if tokens.len() + 64 > limit {
            return Err(format!(
                "Das Gespräch ist für den Gesprächsspeicher zu lang ({} von {limit} Tokens). Bitte ein neues Gespräch beginnen.",
                tokens.len()
            ));
        }
        // Gleichen Anfang weiterverwenden: Nur der neue Teil muss gelesen werden.
        let mut keep = self
            .cached
            .iter()
            .zip(&tokens)
            .take_while(|(a, b)| a == b)
            .count();
        if keep == tokens.len() {
            keep = keep.saturating_sub(1); // Mindestens ein Token lesen, damit es Logits gibt.
        }
        // Gleichbleibende Anfänge (Werkzeuge, System-Text) in Tokens.
        let marks: Vec<usize> = job
            .stable
            .iter()
            .filter_map(|end| job.prompt.get(..*end))
            .enumerate()
            .filter_map(|(index, prefix)| {
                // Die letzten Tokens eines Anfangs hängen vom Text danach ab: weglassen.
                // So ergibt derselbe Anfang immer dieselben Tokens, auch beim Vorwärmen.
                if index == self.prefix_tokens.len() {
                    self.prefix_tokens.push(Default::default());
                }
                let entry = &mut self.prefix_tokens[index];
                if entry.0 != prefix {
                    *entry = (
                        prefix.to_owned(),
                        model.vocab().tokenize(prefix.as_bytes(), false, true),
                    );
                }
                let part = &entry.1;
                let n = part.len().saturating_sub(CHECKPOINT_MARGIN);
                (n > 0 && n + 1 < tokens.len() && part[..n] == tokens[..n]).then_some(n)
            })
            .collect();
        // Vorwärmen, obwohl der Anfang schon da ist: nichts tun, das laufende Gespräch bleibt.
        if job.prefill_only && marks.iter().all(|n| *n <= keep) {
            return Ok(());
        }
        let mut keep = self.rewind(keep);
        self.cached.truncate(keep);
        // Längeren Anfang von der Festplatte holen, statt ihn neu zu lesen.
        for (index, n) in marks.iter().enumerate().rev() {
            if *n > keep && self.load_prefix(index, &tokens).is_some() {
                break;
            }
        }
        keep = self.cached.len();
        let _ = job.events.send(Event::Started {
            prompt_tokens: tokens.len(),
        });
        // Zwischenstände: an den gleichbleibenden Anfängen und kurz vor dem Ende.
        // Die nächste Runde (oder das nächste Gespräch) setzt dort an.
        let mut stops: Vec<usize> = marks.clone();
        if tokens.len() > CHECKPOINT_MARGIN + 1 {
            stops.push(tokens.len() - CHECKPOINT_MARGIN);
        }
        stops.retain(|at| *at > keep);
        stops.sort_unstable();
        stops.dedup();
        let mut batch = LlamaBatch::new(BATCH, 1);
        let mut pos = keep;
        while pos < tokens.len() {
            if job.stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            let mut end = (pos + BATCH).min(tokens.len());
            if let Some(at) = stops.iter().find(|at| pos < **at && **at < end) {
                end = *at;
            }
            batch.clear();
            for (i, token) in tokens[pos..end].iter().enumerate() {
                let at = pos + i;
                batch
                    .add(*token, at as i32, &[0], at + 1 == tokens.len())
                    .map_err(|e| e.to_string())?;
            }
            self.ctx
                .decode(&mut batch)
                .map_err(|e| format!("Die KI-Engine konnte den Text nicht lesen: {e}"))?;
            self.cached.extend_from_slice(&tokens[pos..end]);
            pos = end;
            if stops.contains(&pos) {
                self.save_checkpoint(pos);
            }
            if let Some(index) = marks.iter().position(|n| *n == pos) {
                self.save_prefix(index, &tokens[..pos]);
            }
        }
        if job.prefill_only {
            return Ok(());
        }
        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::penalties(model.n_vocab(), 64, 1.05, 0.0, 0.0),
            LlamaSampler::top_k(20),
            LlamaSampler::top_p(0.8, 1),
            LlamaSampler::temp(0.7),
            LlamaSampler::dist(rand::random()),
        ]);
        let vocab = model.vocab();
        let mut bytes: Vec<u8> = Vec::new();
        let mut sent = 0usize;
        let mut logits_index = batch.n_tokens() - 1;
        let started = Instant::now();
        loop {
            if job.stop.load(Ordering::SeqCst) {
                break;
            }
            let token = sampler.sample(&self.ctx, logits_index);
            sampler.accept(token);
            if vocab.is_eog(token) {
                break;
            }
            bytes.extend(vocab.token_to_piece(token, false, None));
            // Nur vollständige UTF-8-Zeichen weitergeben.
            let valid = match std::str::from_utf8(&bytes[sent..]) {
                Ok(_) => bytes.len(),
                Err(e) => sent + e.valid_up_to(),
            };
            if valid > sent {
                let piece = String::from_utf8_lossy(&bytes[sent..valid]).into_owned();
                sent = valid;
                if job.events.send(Event::Text(piece)).is_err() {
                    break;
                }
            }
            if self.cached.len() + 1 >= limit {
                break;
            }
            batch.clear();
            batch
                .add(token, self.cached.len() as i32, &[0], true)
                .map_err(|e| e.to_string())?;
            self.ctx
                .decode(&mut batch)
                .map_err(|e| format!("Die KI-Engine ist beim Schreiben gestolpert: {e}"))?;
            self.cached.push(token);
            logits_index = 0;
            if started.elapsed() > Duration::from_secs(600) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_uses_the_fastest_cpu_instructions() {
        backend().unwrap();
        // SAFETY: llama.cpp liefert eine statische, nullterminierte Zeichenkette.
        let info = unsafe { std::ffi::CStr::from_ptr(llama_cpp_sys_2::llama_print_system_info()) }
            .to_string_lossy()
            .into_owned();
        assert!(info.contains("CPU"), "kein Rechenbaustein geladen: {info}");
        if std::arch::is_x86_feature_detected!("avx2") {
            assert!(info.contains("AVX2 = 1"), "AVX2 nicht genutzt: {info}");
        }
    }

    /// Prüft mit einem echten Modell, ob die Grafikkarte Schichten übernimmt.
    /// Aufruf: `JAMES_TEST_GGUF=<Pfad> cargo test --lib gpu -- --ignored --nocapture`
    #[test]
    #[ignore = "lädt ein echtes Modell; JAMES_TEST_GGUF setzen"]
    fn gpu_offloads_layers_of_an_installed_model() {
        let path = std::env::var_os("JAMES_TEST_GGUF")
            .map(PathBuf::from)
            .expect("JAMES_TEST_GGUF setzen");
        let backend = backend().unwrap();
        let (model, gpu_layers) = load_model(backend, &path, MemoryMode::Spar).unwrap();
        let layers = model.n_layer() + 1;
        println!("Grafikkarte: {gpu_layers} von {layers} Schichten");
        let system = crate::agent_system_prompt(&crate::Settings::default());
        let count = |text: &str| model.vocab().tokenize(text.as_bytes(), false, true).len();
        println!("Systemprompt: {} Tokens", count(&system));
        if let Ok(file) = std::env::var("JAMES_COMPARE_PROMPT") {
            println!(
                "Vergleichsprompt: {} Tokens",
                count(&std::fs::read_to_string(file).unwrap())
            );
        }
        if gpu_available() {
            assert!(
                gpu_layers > 0,
                "Vulkan ist verfügbar, aber keine Schicht wurde ausgelagert"
            );
        }
        // Wirklich einen Token rechnen lassen: Das prüft Rechnen und Speicher auf dem Gerät,
        // nicht nur das Laden der Gewichte.
        let tokens = model.vocab().tokenize(b"Hallo", true, true);
        let mut session = Session::new(&model, backend, MemoryMode::Extra, &path).unwrap();
        let mut batch = LlamaBatch::new(tokens.len().max(1) + 1, 1);
        batch.add_sequence(&tokens, 0, false).unwrap();
        session.ctx.decode(&mut batch).unwrap();
        let mut sampler = LlamaSampler::greedy();
        let token = sampler.sample(&session.ctx, batch.n_tokens() - 1);
        println!("Nächster Token: {token}");
        assert!(token.0 >= 0, "keine gültige Antwort vom Modell");
    }

    /// Misst Prompt und Antwort in Tokens pro Sekunde, mit und ohne Grafikkarte.
    /// Aufruf: `JAMES_TEST_GGUF=<Pfad> cargo test --lib measures_tokens_per_second -- --ignored --nocapture`
    /// Für den Prozessorlauf zusätzlich `JAMES_BENCH_CPU=1` setzen, für mehr Tokens `JAMES_BENCH_TOKENS`.
    #[test]
    #[ignore = "lädt ein echtes Modell; JAMES_TEST_GGUF setzen"]
    fn measures_tokens_per_second() {
        use std::time::Instant;

        let path = std::env::var_os("JAMES_TEST_GGUF")
            .map(PathBuf::from)
            .expect("JAMES_TEST_GGUF setzen");
        let wanted: usize = std::env::var("JAMES_BENCH_TOKENS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(48);
        let backend = backend().unwrap();
        let (model, gpu_layers) = if std::env::var_os("JAMES_BENCH_CPU").is_some() {
            // Gewollt ohne Grafikbeschleunigung: reine Prozessormessung.
            let params = LlamaModelParams::default().with_n_gpu_layers(0);
            let model = LlamaModel::load_from_file(backend, &path, &params).unwrap();
            (model, 0)
        } else {
            load_model(backend, &path, MemoryMode::Spar).unwrap()
        };
        println!(
            "Schichten auf der Grafikkarte: {gpu_layers} von {}",
            model.n_layer() + 1
        );

        let prompt =
            "James ist ein persönlicher Assistent auf diesem PC und beantwortet Fragen auf Deutsch. "
                .repeat(12)
                + "\nSchreibe eine ausführliche Erklärung, wie ein Verbrennungsmotor funktioniert.";
        let tokens = model.vocab().tokenize(prompt.as_bytes(), true, true);

        // Ein voller Lauf vorweg: Der erste Decode mit dieser Stapelgröße kompiliert sonst
        // die Grafik-Shader und würde die Messung um viele Sekunden verzerren.
        let mut warm = LlamaBatch::new(tokens.len().max(1), 1);
        warm.add_sequence(&tokens, 0, false).unwrap();
        let mut warm_ctx = model
            .new_context(
                backend,
                context_params(MemoryMode::Spar, cache_type(MemoryMode::Spar)),
            )
            .unwrap();
        warm_ctx.decode(&mut warm).unwrap();
        drop(warm_ctx);

        let mut ctx = model
            .new_context(
                backend,
                context_params(MemoryMode::Spar, cache_type(MemoryMode::Spar)),
            )
            .unwrap();
        let mut batch = LlamaBatch::new(tokens.len().max(1), 1);
        batch.add_sequence(&tokens, 0, false).unwrap();
        let start = Instant::now();
        ctx.decode(&mut batch).unwrap();
        let prompt_seconds = start.elapsed().as_secs_f64();

        let mut sampler = LlamaSampler::greedy();
        let mut step = LlamaBatch::new(1, 1);
        let start = Instant::now();
        let mut produced = 0usize;
        for _ in 0..wanted {
            let token = sampler.sample(&ctx, -1);
            if model.vocab().is_eog(token) {
                break;
            }
            step.clear();
            step.add(token, (tokens.len() + produced) as i32, &[0], true)
                .unwrap();
            ctx.decode(&mut step).unwrap();
            produced += 1;
        }
        let answer_seconds = start.elapsed().as_secs_f64();
        println!(
            "Prompt: {} Tokens in {prompt_seconds:.2} s ({:.1} Tokens/s)",
            tokens.len(),
            tokens.len() as f64 / prompt_seconds
        );
        println!(
            "Antwort: {produced} Tokens in {answer_seconds:.2} s ({:.1} Tokens/s)",
            produced as f64 / answer_seconds
        );
        assert!(tokens.len() > 50, "Testprompt zu kurz");
        assert!(produced > 0, "keine Antwort erzeugt");
    }

    #[test]
    fn models_that_do_not_fit_into_memory_are_refused() {
        const GB: u64 = 1_000_000_000;
        assert!(memory_verdict(GB, 8 * GB, 16 * GB).is_ok());
        let busy = memory_verdict(6 * GB, 4 * GB, 16 * GB).unwrap_err();
        assert!(busy.contains("frei sind 4,0 GB"), "{busy}");
        let huge = memory_verdict(62 * GB, 12 * GB, 16 * GB).unwrap_err();
        assert!(huge.contains("der PC hat nur 16,0 GB"), "{huge}");
        assert!(
            memory_verdict(GB, 0, 0).is_ok(),
            "unbekannter Speicher hält nicht auf"
        );
    }

    #[test]
    fn only_plain_gguf_file_names_are_accepted() {
        assert!(valid_file_name("Qwen3.5-2B-Q4_K_M.gguf"));
        assert!(!valid_file_name("../evil.gguf"));
        assert!(!valid_file_name("C:\\x.gguf"));
        assert!(!valid_file_name("model.bin"));
        assert!(!valid_file_name(".gguf"));
        assert!(model_path("a b.gguf").is_none());
    }

    #[test]
    fn reads_the_chat_template_from_a_gguf_header() {
        let dir = std::env::temp_dir().join(format!("james-gguf-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.gguf");
        let mut data = Vec::new();
        data.extend(b"GGUF");
        data.extend(3u32.to_le_bytes());
        data.extend(0u64.to_le_bytes()); // Tensoren
        data.extend(2u64.to_le_bytes()); // Einträge
        let string = |data: &mut Vec<u8>, s: &str| {
            data.extend((s.len() as u64).to_le_bytes());
            data.extend(s.as_bytes());
        };
        string(&mut data, "general.architecture");
        data.extend(8u32.to_le_bytes());
        string(&mut data, "qwen35");
        string(&mut data, "tokenizer.chat_template");
        data.extend(8u32.to_le_bytes());
        string(&mut data, "{{ messages }}");
        std::fs::write(&path, data).unwrap();
        assert_eq!(read_template(&path).unwrap(), "{{ messages }}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Fragt das echte Standardmodell. Braucht die Datei in `%LOCALAPPDATA%\James\models`.
    fn system_of(messages: &serde_json::Value) -> &str {
        messages[0]["content"].as_str().unwrap_or("")
    }

    fn ask(
        path: &Path,
        messages: &serde_json::Value,
        tools: &serde_json::Value,
    ) -> (String, Duration) {
        let template = template_for(path).unwrap();
        let prompt = template::render(&template, messages, tools).unwrap();
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        submit(Job {
            path: path.to_path_buf(),
            mode: MemoryMode::Spar,
            stable: template::stable_prefixes(&template, system_of(messages), tools, &prompt),
            prompt,
            prefill_only: false,
            stop: Arc::new(AtomicBool::new(false)),
            events,
        })
        .unwrap();
        let started = Instant::now();
        let mut text = String::new();
        let mut first = None;
        while let Some(event) = receiver.blocking_recv() {
            match event {
                Event::Started { prompt_tokens } => {
                    eprintln!(
                        "Prompt: {prompt_tokens} Tokens nach {:?}",
                        started.elapsed()
                    )
                }
                Event::Text(t) => {
                    first.get_or_insert(started.elapsed());
                    text.push_str(&t)
                }
                Event::Done => break,
                Event::Error(e) => panic!("Engine-Fehler: {e}"),
            }
        }
        eprintln!(
            "Erstes Token nach {first:?}, fertig nach {:?}: {text:?}",
            started.elapsed()
        );
        (text, first.unwrap_or_default())
    }

    /// Modell für die echten Tests: `JAMES_TEST_GGUF` oder das Standardmodell.
    fn real_model_path() -> PathBuf {
        std::env::var_os("JAMES_TEST_GGUF")
            .map(PathBuf::from)
            .unwrap_or_else(|| model_path(STANDARD_FILE).expect("Standardmodell fehlt"))
    }

    #[test]
    #[ignore = "lädt das echte Modell; JAMES_TEST_GGUF oder das Standardmodell"]
    fn real_model_answers_and_calls_tools() {
        use serde_json::json;
        let path = real_model_path();
        assert!(path.is_file(), "Modell fehlt: {}", path.display());
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        // Ohne gespeicherte Anfänge beginnen, damit die erste Runde wirklich alles liest.
        for index in 0..2 {
            let _ = std::fs::remove_file(prefix_file(&file, MemoryMode::Spar, index));
        }

        let (text, _) = ask(
            &path,
            &json!([
                {"role": "system", "content": "Du bist James. Antworte kurz auf Deutsch."},
                {"role": "user", "content": "Was ist die Hauptstadt von Österreich?"}
            ]),
            &json!([]),
        );
        assert!(toolcall::strip_thinking(&text).contains("Wien"), "{text}");
        assert_eq!(loaded().map(|l| l.file), Some(file.clone()));

        let schema = json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]});
        // Viele Werkzeuge wie in James: ein langer Prompt, der nur einmal gelesen werden soll.
        let mut tools = vec![json!({"type": "function", "function": {
            "name": "get_weather", "description": "Aktuelles Wetter für eine Stadt", "parameters": schema
        }})];
        for i in 0..30 {
            tools.push(json!({"type": "function", "function": {
                "name": format!("notiz_{i}"),
                "description": format!("Speichert, sucht oder ändert Notizen der Sammlung {i} des Nutzers."),
                "parameters": {"type": "object", "properties": {"text": {"type": "string", "description": "Inhalt der Notiz"}}}
            }}));
        }
        let tools = serde_json::Value::Array(tools);
        let mut messages = json!([
            {"role": "system", "content": "Du bist James. Nutze Werkzeuge, wenn sie helfen."},
            {"role": "user", "content": "Wie ist das Wetter in Graz?"}
        ]);
        let (text, cold) = ask(&path, &messages, &tools);
        let (_, calls) = toolcall::split(&text, &|name| {
            (name == "get_weather").then(|| schema.clone())
        });
        assert_eq!(calls.len(), 1, "{text}");
        assert_eq!(calls[0].name, "get_weather");
        assert!(
            calls[0].arguments["city"]
                .as_str()
                .unwrap_or("")
                .contains("Graz"),
            "{text}"
        );

        // Zweite Runde mit dem Ergebnis: Der schon gelesene Anfang wird weiterverwendet.
        let list = messages.as_array_mut().unwrap();
        list.push(json!({"role": "assistant", "content": "", "tool_calls": [
            {"id": "1", "type": "function", "function": {"name": "get_weather", "arguments": calls[0].arguments}}
        ]}));
        list.push(json!({"role": "tool", "tool_call_id": "1", "content": "Graz: 12 Grad, sonnig"}));
        let (text, warm) = ask(&path, &messages, &tools);
        assert!(text.contains("12"), "{text}");
        assert!(
            warm * 3 < cold,
            "zweite Runde liest alles neu: {warm:?} statt deutlich unter {cold:?}"
        );

        // Neues Gespräch nach dem Freigeben: Werkzeuge und System-Text kommen von der Festplatte.
        unload();
        while loaded().is_some() {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(prefix_file(&file, MemoryMode::Spar, 1).is_file());
        let fresh_messages = json!([
            {"role": "system", "content": "Du bist James. Nutze Werkzeuge, wenn sie helfen."},
            {"role": "user", "content": "Wie ist das Wetter in Linz?"}
        ]);
        let (text, fresh) = ask(&path, &fresh_messages, &tools);
        assert!(text.contains("Linz"), "{text}");
        assert!(
            fresh * 2 < cold,
            "neues Gespräch liest die Werkzeuge neu: {fresh:?} statt deutlich unter {cold:?}"
        );

        unload();
        let freed = Instant::now();
        while loaded().is_some() && freed.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            loaded().is_none(),
            "Modell bleibt nach dem Freigeben geladen"
        );
    }
}
