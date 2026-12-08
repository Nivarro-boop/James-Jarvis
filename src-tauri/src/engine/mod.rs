//! Eingebaute KI-Engine: GGUF-Modelle laufen direkt in James (llama.cpp über `llama-cpp-2`).
//! Kein Ollama, kein Server, kein Fenster. Das Modell lädt erst bei der ersten Frage und wird
//! nach einer Pause wieder freigegeben, damit Arbeits- und Grafikspeicher frei bleiben.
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
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use serde::Serialize;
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
    pub stop: Arc<AtomicBool>,
    pub events: tokio::sync::mpsc::UnboundedSender<Event>,
}

/// Was gerade geladen ist, für das Modelle-Fenster.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Loaded {
    pub file: String,
    pub size: u64,
    pub context: u32,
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

/// Rechenkerne für die Antwort: die echten Kerne, damit der PC bedienbar bleibt.
fn threads() -> i32 {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    (logical / 2).clamp(1, 16) as i32
}

fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut backend = LlamaBackend::init().map_err(|e| e.to_string())?;
            backend.void_logs();
            Ok(backend)
        })
        .as_ref()
        .map_err(|e| format!("Die KI-Engine startet nicht: {e}"))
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
        let model = match load_model(backend, &path) {
            Ok(model) => model,
            Err(e) => {
                let _ = job.events.send(Event::Error(e));
                continue;
            }
        };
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
            if job.path != path {
                pending = Some(job);
                break;
            }
            idle = idle_time(job.mode);
            let context = job.mode.context();
            if session.as_ref().is_some_and(|s| s.mode != job.mode) {
                session = None;
            }
            if session.is_none() {
                match Session::new(&model, backend, job.mode) {
                    Ok(s) => session = Some(s),
                    Err(e) => {
                        let _ = job.events.send(Event::Error(e));
                        continue;
                    }
                }
            }
            let s = session.as_mut().unwrap();
            *loaded.lock().unwrap() = Some(Loaded {
                file: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                size: model.size(),
                context,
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

fn load_model(backend: &LlamaBackend, path: &Path) -> Result<LlamaModel, String> {
    if !path.is_file() {
        return Err(format!(
            "Das Modell „{}“ ist nicht auf diesem PC. Öffne „Modelle“ und lade es.",
            path.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
        ));
    }
    check_memory(path)?;
    // Nur Prozessor: läuft auf jedem PC. Die Datei wird eingeblendet statt kopiert.
    let params = LlamaModelParams::default().with_n_gpu_layers(0);
    LlamaModel::load_from_file(backend, path, &params)
        .map_err(|e| format!("Das Modell ließ sich nicht laden: {e}"))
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
    mode: MemoryMode,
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

impl<'m> Session<'m> {
    fn new(
        model: &'m LlamaModel,
        backend: &LlamaBackend,
        mode: MemoryMode,
    ) -> Result<Self, String> {
        let params = |kv: KvCacheType| {
            LlamaContextParams::default()
                .with_n_ctx(NonZeroU32::new(mode.context()))
                .with_n_batch(BATCH as u32)
                .with_n_ubatch(BATCH as u32)
                .with_n_threads(threads())
                .with_n_threads_batch(threads())
                .with_type_k(kv)
                .with_type_v(kv)
        };
        // Sparmodi komprimieren den Gesprächsspeicher; geht das nicht, ungepackt weiter.
        let kv = cache_type(mode);
        let ctx = model
            .new_context(backend, params(kv))
            .or_else(|e| match kv {
                KvCacheType::F16 => Err(e),
                _ => model.new_context(backend, params(KvCacheType::F16)),
            })
            .map_err(|e| format!("Zu wenig Speicher für das Modell: {e}"))?;
        Ok(Self {
            ctx,
            cached: Vec::new(),
            mode,
        })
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
        if keep < self.cached.len() {
            let removed = self
                .ctx
                .clear_kv_cache_seq(Some(0), Some(keep as u32), None)
                .unwrap_or(false);
            if !removed {
                // Modelle mit rekurrentem Zustand (Qwen 3.5) können nicht teilweise zurück.
                self.ctx.clear_kv_cache();
                keep = 0;
            }
        }
        self.cached.truncate(keep);
        let _ = job.events.send(Event::Started {
            prompt_tokens: tokens.len(),
        });
        let mut batch = LlamaBatch::new(BATCH, 1);
        let rest = &tokens[keep..];
        for (chunk_index, chunk) in rest.chunks(BATCH).enumerate() {
            if job.stop.load(Ordering::SeqCst) {
                self.cached.extend_from_slice(&rest[..chunk_index * BATCH]);
                return Ok(());
            }
            batch.clear();
            let last_chunk = (chunk_index + 1) * BATCH >= rest.len();
            for (i, token) in chunk.iter().enumerate() {
                let pos = (keep + chunk_index * BATCH + i) as i32;
                let logits = last_chunk && i == chunk.len() - 1;
                batch
                    .add(*token, pos, &[0], logits)
                    .map_err(|e| e.to_string())?;
            }
            self.ctx
                .decode(&mut batch)
                .map_err(|e| format!("Die KI-Engine konnte den Text nicht lesen: {e}"))?;
            self.cached.extend_from_slice(chunk);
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
    fn ask(path: &Path, messages: &serde_json::Value, tools: &serde_json::Value) -> String {
        let template = template_for(path).unwrap();
        let prompt = template::render(&template, messages, tools).unwrap();
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        submit(Job {
            path: path.to_path_buf(),
            mode: MemoryMode::Spar,
            prompt,
            stop: Arc::new(AtomicBool::new(false)),
            events,
        })
        .unwrap();
        let started = Instant::now();
        let mut text = String::new();
        while let Some(event) = receiver.blocking_recv() {
            match event {
                Event::Started { prompt_tokens } => {
                    eprintln!(
                        "Prompt: {prompt_tokens} Tokens nach {:?}",
                        started.elapsed()
                    )
                }
                Event::Text(t) => text.push_str(&t),
                Event::Done => break,
                Event::Error(e) => panic!("Engine-Fehler: {e}"),
            }
        }
        eprintln!("Antwort nach {:?}: {text:?}", started.elapsed());
        text
    }

    #[test]
    #[ignore = "lädt das echte Modell (rund 2 GB Arbeitsspeicher)"]
    fn real_model_answers_and_calls_tools() {
        use serde_json::json;
        let path = model_path(STANDARD_FILE).unwrap();
        assert!(path.is_file(), "Modell fehlt: {}", path.display());

        let text = ask(
            &path,
            &json!([
                {"role": "system", "content": "Du bist James. Antworte kurz auf Deutsch."},
                {"role": "user", "content": "Was ist die Hauptstadt von Österreich?"}
            ]),
            &json!([]),
        );
        assert!(toolcall::strip_thinking(&text).contains("Wien"), "{text}");
        assert_eq!(loaded().map(|l| l.file), Some(STANDARD_FILE.to_string()));

        let schema = json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]});
        let tools = json!([{"type": "function", "function": {
            "name": "get_weather", "description": "Aktuelles Wetter für eine Stadt", "parameters": schema
        }}]);
        let text = ask(
            &path,
            &json!([
                {"role": "system", "content": "Du bist James. Nutze Werkzeuge, wenn sie helfen."},
                {"role": "user", "content": "Wie ist das Wetter in Graz?"}
            ]),
            &tools,
        );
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
