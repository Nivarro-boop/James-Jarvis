//! Verbrauch lokaler KI-Modelle (Ollama, LM Studio): Tokens, Rechenzeit und, wo die Grafikkarte zählt
//! (NVIDIA), gemessene Energie. Gleiche Tabelle und Rechnung wie im früheren C++-Kern (native/src/db.cpp, gpu.cpp).

use crate::db::Db;
use crate::events::{Emitter, UiEvent};
use anyhow::Result;
use rusqlite::params;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS local_usage (day TEXT PRIMARY KEY, requests INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0, ms INTEGER NOT NULL DEFAULT 0, estimated INTEGER NOT NULL DEFAULT 0, gpu_mj INTEGER NOT NULL DEFAULT 0, gpu_ms INTEGER NOT NULL DEFAULT 0);";

/// Eine Anfrage an ein lokales Modell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocalUsage {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub ms: i64,
    /// Tokens aus der Textlänge geschätzt, weil der Server keine genannt hat.
    pub estimated: bool,
    /// Gemessene Energie der Grafikkarte in Millijoule.
    pub gpu_mj: Option<i64>,
}

/// Grobe Schätzung: etwa 3,5 Byte je Token.
pub fn estimate_tokens(bytes: usize) -> i64 {
    (bytes * 2).div_ceil(7) as i64
}

impl Db {
    pub fn add_local_usage(&self, day: &str, usage: &LocalUsage) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let ms = usage.ms.max(0);
        // Gemessene Energie gehört zur Rechenzeit derselben Anfrage; ohne Messung zählt die Zeit nur für die Schätzung.
        let (measured_mj, measured_ms) = match usage.gpu_mj {
            Some(mj) => (mj.max(0), ms),
            None => (0, 0),
        };
        conn.execute(
            "INSERT INTO local_usage (day, requests, prompt_tokens, completion_tokens, ms, estimated, gpu_mj, gpu_ms) \
             VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT(day) DO UPDATE SET requests=requests+1, prompt_tokens=prompt_tokens+excluded.prompt_tokens, \
             completion_tokens=completion_tokens+excluded.completion_tokens, ms=ms+excluded.ms, estimated=estimated+excluded.estimated, \
             gpu_mj=gpu_mj+excluded.gpu_mj, gpu_ms=gpu_ms+excluded.gpu_ms",
            params![
                day,
                usage.prompt_tokens.max(0),
                usage.completion_tokens.max(0),
                ms,
                usage.estimated as i64,
                measured_mj,
                measured_ms
            ],
        )?;
        Ok(())
    }

    /// Summen für heute, diesen Monat und insgesamt; `today` als YYYY-MM-DD.
    pub fn local_usage(&self, today: &str) -> Result<Value> {
        let conn = self.conn.lock().unwrap();
        let sum = |since: &str| -> Result<Value> {
            Ok(conn.query_row(
                "SELECT COALESCE(SUM(requests),0), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0), \
                 COALESCE(SUM(ms),0), COALESCE(SUM(estimated),0), COALESCE(MIN(day),''), COALESCE(SUM(gpu_mj),0), \
                 COALESCE(SUM(gpu_ms),0) FROM local_usage WHERE day >= ?1",
                [since],
                |r| {
                    Ok(json!({
                        "requests": r.get::<_, i64>(0)?, "prompt_tokens": r.get::<_, i64>(1)?,
                        "completion_tokens": r.get::<_, i64>(2)?, "ms": r.get::<_, i64>(3)?,
                        "estimated": r.get::<_, i64>(4)?, "since": r.get::<_, String>(5)?,
                        "gpu_mj": r.get::<_, i64>(6)?, "gpu_ms": r.get::<_, i64>(7)?,
                    }))
                },
            )?)
        };
        let month = format!("{}01", today.get(..8).unwrap_or(today));
        Ok(json!({ "today": sum(today)?, "month": sum(&month)?, "total": sum("")? }))
    }

    pub fn reset_local_usage(&self) -> Result<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM local_usage", [])?;
        Ok(())
    }
}

/// Zählt Anfragen lokaler Modelle und meldet den neuen Stand an die Oberfläche.
pub struct UsageMeter {
    db: Arc<Db>,
    emit: Emitter,
    last: Mutex<Value>,
}

static METER: OnceLock<Arc<UsageMeter>> = OnceLock::new();

/// Der Zähler des laufenden Programms; ohne ihn (Tests, Hilfsprogramme) wird nichts gezählt.
pub fn install(meter: Arc<UsageMeter>) {
    let _ = METER.set(meter);
}

/// Zählt eine Anfrage, wenn ein Zähler installiert ist.
pub fn record(usage: &LocalUsage) {
    if let Some(meter) = METER.get() {
        meter.record(usage);
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

impl UsageMeter {
    pub fn new(db: Arc<Db>, emit: Emitter) -> Arc<Self> {
        Arc::new(Self {
            db,
            emit,
            last: Mutex::new(Value::Null),
        })
    }

    pub fn record(&self, usage: &LocalUsage) {
        // Datenbank kurz belegt: Diese eine Anfrage fehlt dann in der Statistik.
        if self.db.add_local_usage(&today(), usage).is_err() {
            return;
        }
        *self.last.lock().unwrap() = json!({
            "prompt_tokens": usage.prompt_tokens, "completion_tokens": usage.completion_tokens,
            "ms": usage.ms, "estimated": usage.estimated, "gpu_mj": usage.gpu_mj,
        });
        (self.emit)(UiEvent::LocalUsage {
            usage: self.summary(),
        });
    }

    pub fn summary(&self) -> Value {
        let Ok(mut out) = self.db.local_usage(&today()) else {
            return Value::Null;
        };
        out["last"] = self.last.lock().unwrap().clone();
        out
    }

    pub fn reset(&self) -> Result<Value> {
        self.db.reset_local_usage()?;
        *self.last.lock().unwrap() = Value::Null;
        let summary = self.summary();
        (self.emit)(UiEvent::LocalUsage {
            usage: summary.clone(),
        });
        Ok(summary)
    }
}

/// Energiezähler aller NVIDIA-Grafikkarten seit Treiberstart in Millijoule; None ohne NVIDIA oder Zähler.
#[cfg(windows)]
pub fn gpu_energy_mj() -> Option<u64> {
    nvml::energy()
}

#[cfg(not(windows))]
pub fn gpu_energy_mj() -> Option<u64> {
    None
}

#[cfg(windows)]
mod nvml {
    use std::sync::OnceLock;
    use windows::core::{s, HSTRING, PCSTR};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_WITH_ALTERED_SEARCH_PATH,
    };

    // Ausschnitt aus nvml.h: Jede Funktion liefert 0 (NVML_SUCCESS) bei Erfolg.
    type Device = *mut std::ffi::c_void;
    type InitFn = unsafe extern "C" fn() -> i32;
    type CountFn = unsafe extern "C" fn(*mut u32) -> i32;
    type HandleFn = unsafe extern "C" fn(u32, *mut Device) -> i32;
    type EnergyFn = unsafe extern "C" fn(Device, *mut u64) -> i32;

    struct Nvml {
        energy: EnergyFn,
        devices: Vec<usize>,
    }

    /// Nur aus dem Systemordner oder dem NVIDIA-Programmordner laden, nie aus dem Arbeitsordner.
    fn load() -> Option<HMODULE> {
        unsafe {
            if let Ok(library) = LoadLibraryExW(
                &HSTRING::from("nvml.dll"),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            ) {
                return Some(library);
            }
            let programs = std::env::var_os("ProgramW6432")?;
            let path = std::path::PathBuf::from(programs)
                .join("NVIDIA Corporation")
                .join("NVSMI")
                .join("nvml.dll");
            if !path.is_file() {
                return None;
            }
            LoadLibraryExW(
                &HSTRING::from(path.as_os_str()),
                None,
                LOAD_WITH_ALTERED_SEARCH_PATH,
            )
            .ok()
        }
    }

    fn symbol<T>(library: HMODULE, name: PCSTR) -> Option<T> {
        // SAFETY: Die Signaturen stammen aus nvml.h; T ist immer ein passender Funktionszeiger.
        unsafe { GetProcAddress(library, name).map(|f| std::mem::transmute_copy(&f)) }
    }

    fn open() -> Option<Nvml> {
        let library = load()?;
        let init: InitFn = symbol(library, s!("nvmlInit_v2"))?;
        let count: CountFn = symbol(library, s!("nvmlDeviceGetCount_v2"))?;
        let handle: HandleFn = symbol(library, s!("nvmlDeviceGetHandleByIndex_v2"))?;
        let energy: EnergyFn = symbol(library, s!("nvmlDeviceGetTotalEnergyConsumption"))?;
        // SAFETY: Aufrufe laut NVML-Dokumentation; Zeiger zeigen auf lokale Variablen.
        unsafe {
            if init() != 0 {
                return None;
            }
            let mut found = 0u32;
            if count(&mut found) != 0 {
                return None;
            }
            let mut devices = Vec::new();
            for i in 0..found.min(16) {
                let mut device: Device = std::ptr::null_mut();
                let mut reading = 0u64;
                if handle(i, &mut device) == 0 && energy(device, &mut reading) == 0 {
                    devices.push(device as usize);
                }
            }
            // Die Bibliothek bleibt bis zum Ende des Programms geladen.
            Some(Nvml { energy, devices })
        }
    }

    pub fn energy() -> Option<u64> {
        static NVML: OnceLock<Option<Nvml>> = OnceLock::new();
        let nvml = NVML.get_or_init(open).as_ref()?;
        if nvml.devices.is_empty() {
            return None;
        }
        let mut total = 0u64;
        for &device in &nvml.devices {
            let mut reading = 0u64;
            // SAFETY: Gerät stammt aus nvmlDeviceGetHandleByIndex_v2 und bleibt gültig, solange NVML geladen ist.
            if unsafe { (nvml.energy)(device as Device, &mut reading) } != 0 {
                return None;
            }
            total += reading;
        }
        Some(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_sums_days_months_and_measured_energy() {
        let db = Db::memory().unwrap();
        let measured = LocalUsage {
            prompt_tokens: 100,
            completion_tokens: 20,
            ms: 1500,
            estimated: false,
            gpu_mj: Some(9000),
        };
        let guessed = LocalUsage {
            prompt_tokens: 50,
            completion_tokens: -3,
            ms: -10,
            estimated: true,
            gpu_mj: None,
        };
        db.add_local_usage("2026-10-31", &measured).unwrap();
        db.add_local_usage("2026-11-28", &measured).unwrap();
        db.add_local_usage("2026-11-28", &guessed).unwrap();
        let sums = db.local_usage("2026-11-28").unwrap();
        assert_eq!(sums["today"]["requests"], 2);
        assert_eq!(sums["today"]["completion_tokens"], 20);
        assert_eq!(sums["today"]["ms"], 1500);
        assert_eq!(sums["today"]["gpu_ms"], 1500);
        assert_eq!(sums["today"]["estimated"], 1);
        assert_eq!(sums["month"]["requests"], 2);
        assert_eq!(sums["total"]["requests"], 3);
        assert_eq!(sums["total"]["since"], "2026-10-31");
        assert_eq!(sums["total"]["gpu_mj"], 18000);
        db.reset_local_usage().unwrap();
        assert_eq!(db.local_usage("2026-11-28").unwrap()["total"]["since"], "");
    }

    #[test]
    fn meter_reports_last_request_and_resets() {
        let events = Arc::new(Mutex::new(0));
        let counter = events.clone();
        let meter = UsageMeter::new(
            Arc::new(Db::memory().unwrap()),
            Arc::new(move |_| *counter.lock().unwrap() += 1),
        );
        meter.record(&LocalUsage {
            prompt_tokens: 7,
            ..Default::default()
        });
        assert_eq!(meter.summary()["last"]["prompt_tokens"], 7);
        assert_eq!(meter.summary()["today"]["requests"], 1);
        let reset = meter.reset().unwrap();
        assert_eq!(reset["last"], Value::Null);
        assert_eq!(reset["total"]["requests"], 0);
        assert_eq!(*events.lock().unwrap(), 2);
        assert_eq!(estimate_tokens(7), 2);
    }

    #[test]
    fn energy_reading_never_panics() {
        let _ = gpu_energy_mj();
    }
}
