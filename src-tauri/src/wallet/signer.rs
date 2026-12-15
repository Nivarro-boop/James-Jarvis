//! Windows CryptoAPI. Only certificates for Pass Type IDs signed by the
//! pinned WWDR G4 can be selected. Windows retains the private key throughout.
use super::{package, Draft, Issuer};
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use windows::{
    core::{s, w, PCSTR, PSTR},
    Win32::Security::Cryptography::*,
};

// Public Apple intermediate, not a signing key. Source and fingerprint in docs/APPLE-WALLET.md.
// https://www.apple.com/certificateauthority/AppleWWDRCAG4.cer
const WWDR: &[u8] = include_bytes!("AppleWWDRCAG4.cer");
const SIGN_ERROR: &str = "Windows konnte den Pass nicht signieren. Bitte den privaten Schlüssel des Passzertifikats prüfen.";

// Both handles are local to the blocking worker thread. Every owned certificate
// has one reference independent of the enumeration cursor.
struct Store(HCERTSTORE);
impl Drop for Store {
    fn drop(&mut self) {
        unsafe {
            let _ = CertCloseStore(self.0, 0);
        }
    }
}

struct Cert(*mut CERT_CONTEXT);
impl Drop for Cert {
    fn drop(&mut self) {
        unsafe {
            let _ = CertFreeCertificateContext(Some(self.0));
        }
    }
}

impl Store {
    fn personal() -> Result<Self> {
        unsafe { CertOpenSystemStoreW(HCRYPTPROV_LEGACY::default(), w!("MY")) }
            .map(Self)
            .context("Windows-Zertifikatsspeicher konnte nicht geöffnet werden.")
    }

    fn certificates(&self) -> Vec<Cert> {
        let mut certificates = Vec::new();
        // CertEnumCertificatesInStore releases the previous cursor, including
        // on the final call. Only duplicate contexts escape the loop.
        unsafe {
            let mut cursor = None;
            loop {
                let ptr = CertEnumCertificatesInStore(self.0, cursor);
                if ptr.is_null() {
                    break;
                }
                cursor = Some(ptr as *const CERT_CONTEXT);
                let copy = CertDuplicateCertificateContext(cursor);
                if !copy.is_null() {
                    certificates.push(Cert(copy));
                }
            }
        }
        certificates
    }
}

impl Cert {
    fn from_der(bytes: &[u8]) -> Result<Self> {
        let ptr = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, bytes) };
        if ptr.is_null() {
            bail!("Das WWDR-Zwischenzertifikat kann nicht gelesen werden.");
        }
        Ok(Self(ptr))
    }

    fn subject(&self, oid: PCSTR) -> String {
        let mut value = [0u16; 512];
        // CERT_NAME_ATTR_TYPE takes a null-terminated ASCII OID even for the W API.
        let len = unsafe {
            CertGetNameStringW(
                self.0,
                CERT_NAME_ATTR_TYPE,
                0,
                Some(oid.as_ptr().cast()),
                Some(&mut value),
            )
        } as usize;
        if len <= 1 || len > value.len() {
            return String::new();
        }
        String::from_utf16_lossy(&value[..len - 1])
    }

    fn property(&self, property: u32) -> bool {
        let mut len = 0;
        unsafe { CertGetCertificateContextProperty(self.0, property, None, &mut len) }.is_ok()
            && len > 0
    }

    fn current(&self) -> bool {
        unsafe { CertVerifyTimeValidity(None, (*self.0).pCertInfo) == 0 }
    }

    fn fingerprint(&self) -> String {
        // The context owns the DER buffer until CertFreeCertificateContext.
        let bytes = unsafe {
            std::slice::from_raw_parts((*self.0).pbCertEncoded, (*self.0).cbCertEncoded as usize)
        };
        format!("{:x}", Sha256::digest(bytes))
    }

    fn identity(&self, intermediate: &Cert) -> Option<Issuer> {
        let pass_type = self.subject(s!("0.9.2342.19200300.100.1.1")); // UID
        if !pass_type.starts_with("pass.") || !self.current() || !intermediate.current() {
            return None;
        }
        if ![
            CERT_KEY_PROV_INFO_PROP_ID,
            CERT_KEY_CONTEXT_PROP_ID,
            CERT_NCRYPT_KEY_HANDLE_PROP_ID,
        ]
        .iter()
        .any(|&id| self.property(id))
        {
            return None;
        }
        // On success the API clears each verified flag. A matching issuer
        // name alone (or an unrelated trusted Windows root) is insufficient.
        let mut flags = CERT_STORE_SIGNATURE_FLAG;
        unsafe { CertVerifySubjectCertificateContext(self.0, Some(intermediate.0), &mut flags) }
            .ok()?;
        if flags != 0 {
            return None;
        }
        let issuer = Issuer {
            id: self.fingerprint(),
            pass_type,
            team: self.subject(szOID_ORGANIZATIONAL_UNIT_NAME),
            organization: self.subject(szOID_ORGANIZATION_NAME),
        };
        issuer.valid().then_some(issuer)
    }

    fn sign(&self, intermediate: &Cert, manifest: &[u8]) -> Result<Vec<u8>> {
        // DER UTCTime in the authenticated signingTime attribute (RFC 5652).
        let utc = chrono::Utc::now();
        let year = chrono::Datelike::year(&utc);
        let mut date = if (1950..2050).contains(&year) {
            format!("\x17\x0d{}", utc.format("%y%m%d%H%M%SZ")).into_bytes()
        } else {
            format!("\x18\x0f{}", utc.format("%Y%m%d%H%M%SZ")).into_bytes()
        };
        let mut value = CRYPT_INTEGER_BLOB {
            cbData: date.len() as u32,
            pbData: date.as_mut_ptr(),
        };
        let mut time = CRYPT_ATTRIBUTE {
            pszObjId: PSTR(szOID_RSA_signingTime.as_ptr().cast_mut()),
            cValue: 1,
            rgValue: &mut value,
        };
        let mut certs = [self.0, intermediate.0];
        let encoding = X509_ASN_ENCODING.0 | PKCS_7_ASN_ENCODING.0;
        let params = CRYPT_SIGN_MESSAGE_PARA {
            cbSize: std::mem::size_of::<CRYPT_SIGN_MESSAGE_PARA>() as u32,
            dwMsgEncodingType: encoding,
            pSigningCert: self.0,
            HashAlgorithm: CRYPT_ALGORITHM_IDENTIFIER {
                pszObjId: PSTR(szOID_NIST_sha256.as_ptr().cast_mut()),
                ..Default::default()
            },
            cMsgCert: certs.len() as u32,
            rgpMsgCert: certs.as_mut_ptr(),
            cAuthAttr: 1,
            rgAuthAttr: &mut time,
            dwFlags: CRYPT_MESSAGE_SILENT_KEYSET_FLAG,
            ..Default::default()
        };
        let data = manifest.as_ptr();
        let size = u32::try_from(manifest.len())?;
        let mut len = 0;
        // CryptoAPI borrows the buffers above only during each synchronous
        // call. TRUE creates detached PKCS #7 with the signer and intermediate.
        unsafe {
            CryptSignMessage(&params, true, 1, Some(&data), &size, None, &mut len)
                .context(SIGN_ERROR)?;
        }
        if len == 0 || len > 128 * 1024 {
            bail!(SIGN_ERROR);
        }
        let mut signature = vec![0u8; len as usize];
        unsafe {
            CryptSignMessage(
                &params,
                true,
                1,
                Some(&data),
                &size,
                Some(signature.as_mut_ptr()),
                &mut len,
            )
            .context(SIGN_ERROR)?;
        }
        signature.truncate(len as usize);
        let verify = CRYPT_VERIFY_MESSAGE_PARA {
            cbSize: std::mem::size_of::<CRYPT_VERIFY_MESSAGE_PARA>() as u32,
            dwMsgAndCertEncodingType: encoding,
            ..Default::default()
        };
        unsafe {
            CryptVerifyDetachedMessageSignature(&verify, 0, &signature, 1, &data, &size, None)
        }
        .context("Windows konnte die erzeugte Passsignatur nicht bestätigen.")?;
        Ok(signature)
    }
}

pub(super) fn list() -> Result<Vec<Issuer>> {
    let store = Store::personal()?;
    let intermediate = Cert::from_der(WWDR)?;
    Ok(store
        .certificates()
        .iter()
        .filter_map(|cert| cert.identity(&intermediate))
        .collect())
}

pub(super) fn issue(draft: Draft, id: &str) -> Result<Vec<u8>> {
    // Re-open and re-validate on click. Only the fingerprint is supplied by the UI.
    let store = Store::personal()?;
    let intermediate = Cert::from_der(WWDR)?;
    for cert in store.certificates() {
        if let Some(issuer) = cert
            .identity(&intermediate)
            .filter(|issuer| issuer.id == id)
        {
            return package(draft, &issuer, |manifest| {
                cert.sign(&intermediate, manifest)
            });
        }
    }
    bail!("Kein passendes Apple-Passzertifikat mit privatem Schlüssel gefunden. Bitte die Zertifikate neu laden.")
}

/// Test-only in-memory certificate store. This path is absent from application
/// builds and never imports a key into the user's certificate store.
#[cfg(test)]
pub(super) fn with_test_certificate(pfx: &mut [u8], ca: &[u8], draft: Draft) -> Result<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB {
        cbData: pfx.len() as u32,
        pbData: pfx.as_mut_ptr(),
    };
    let store = Store(unsafe {
        PFXImportCertStore(
            &blob,
            w!("fixture"),
            PKCS12_NO_PERSIST_KEY | PKCS12_PREFER_CNG_KSP,
        )?
    });
    let intermediate = Cert::from_der(ca)?;
    let wwdr = Cert::from_der(WWDR)?;
    for cert in store.certificates() {
        assert!(
            cert.identity(&wwdr).is_none(),
            "Untrusted signer accepted as Apple issuer"
        );
        if let Some(issuer) = cert.identity(&intermediate) {
            assert_eq!(issuer.team, "TEAMTEST01");
            assert_eq!(issuer.pass_type, "pass.example.test");
            return package(draft, &issuer, |manifest| {
                cert.sign(&intermediate, manifest)
            });
        }
    }
    bail!("Windows could not read the temporary test certificate")
}
