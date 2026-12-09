//! API-Keys und Login-Tokens. Liegen als eine Datei in %APPDATA%\Jarvis\secrets.bin,
//! verschlüsselt mit Windows DPAPI (an das Windows-Benutzerkonto gebunden).
//! Geheimnisse gehen nie an die Oberfläche und nie ins Log.

use anyhow::{Context, Result};
use std::{collections::HashMap, fs, path::PathBuf, sync::Mutex};

pub struct Secrets {
    path: Option<PathBuf>,
    map: Mutex<HashMap<String, String>>,
}

impl Secrets {
    pub fn load(path: PathBuf) -> Result<Self> {
        let map = match fs::read(&path) {
            Ok(bytes) => {
                let plain = unprotect(&bytes).with_context(|| format!("Geheimnisse aus {} konnten nicht entschlüsselt werden; die Datei bleibt unverändert", path.display()))?;
                serde_json::from_slice(&plain).with_context(|| {
                    format!(
                        "Geheimnisdatei {} ist ungültig und bleibt unverändert",
                        path.display()
                    )
                })?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Geheimnisse aus {} konnten nicht gelesen werden",
                        path.display()
                    )
                })
            }
        };
        Ok(Self {
            path: Some(path),
            map: Mutex::new(map),
        })
    }

    /// Nur im Speicher – für Tests.
    #[cfg(test)]
    pub fn memory() -> Self {
        Self {
            path: None,
            map: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.map
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .filter(|v| !v.is_empty())
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Leerer Wert löscht den Eintrag.
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        let mut map = self.map.lock().unwrap();
        let mut snapshot = map.clone();
        if value.is_empty() {
            snapshot.remove(key);
        } else {
            snapshot.insert(key.to_string(), value.to_string());
        }
        if let Some(path) = &self.path {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let sealed = protect(&serde_json::to_vec(&snapshot)?)?;
            let tmp = path.with_extension("bin.tmp");
            fs::write(&tmp, sealed)?;
            fs::rename(&tmp, path)?;
        }
        *map = snapshot;
        Ok(())
    }
}

#[cfg(windows)]
fn dpapi(data: &[u8], seal: bool) -> Result<Vec<u8>> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        if seal {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )?;
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )?;
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(out)
    }
}

#[cfg(windows)]
fn protect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi(data, true)
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi(data, false)
}

#[cfg(not(windows))]
fn protect(_data: &[u8]) -> Result<Vec<u8>> {
    anyhow::bail!("Geheimnis-Speicher wird nur unter Windows unterstützt")
}

#[cfg(not(windows))]
fn unprotect(_data: &[u8]) -> Result<Vec<u8>> {
    anyhow::bail!("Geheimnis-Speicher wird nur unter Windows unterstützt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_sets_gets_and_deletes() {
        let s = Secrets::memory();
        assert!(!s.has("k"));
        s.set("k", "v").unwrap();
        assert_eq!(s.get("k").as_deref(), Some("v"));
        s.set("k", "").unwrap();
        assert!(!s.has("k"));
    }

    #[test]
    fn corrupt_secrets_are_reported_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("jarvis-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("secrets.bin");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, b"not encrypted").unwrap();
        assert!(Secrets::load(path.clone()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"not encrypted");
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn file_store_is_encrypted_and_survives_reload() {
        let dir = std::env::temp_dir().join(format!("jarvis-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("secrets.bin");
        let s = Secrets::load(path.clone()).unwrap();
        s.set("anthropic_api_key", "sk-geheim-12345").unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(
            !String::from_utf8_lossy(&raw).contains("sk-geheim-12345"),
            "Datei darf den Key nicht im Klartext enthalten"
        );
        let again = Secrets::load(path).unwrap();
        assert_eq!(
            again.get("anthropic_api_key").as_deref(),
            Some("sk-geheim-12345")
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
