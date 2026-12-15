//! Independent CMS verification with a temporary non-Apple test CA. On
//! Windows this exercises the actual native signer with an in-memory key.
use super::{Draft, Kind};
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn run(&self, args: &[&str]) -> Output {
        Command::new("openssl")
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn openssl(&self, args: &[&str]) -> Vec<u8> {
        let result = self.run(args);
        assert!(
            result.status.success(),
            "openssl {}: {}",
            args[0],
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    }
}

#[test]
fn verify_detached_cms_and_reject_tampering() {
    if Command::new("openssl").arg("version").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "OpenSSL missing in CI");
        eprintln!("OpenSSL not installed, skipping independent CMS test");
        return;
    }
    let dir = Fixture(std::env::temp_dir().join(format!("james-cms-{}", uuid::Uuid::new_v4())));
    std::fs::create_dir(&dir.0).unwrap();
    dir.openssl(&[
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-days",
        "1",
        "-keyout",
        "ca.key",
        "-out",
        "ca.pem",
        "-subj",
        "/CN=Temporary non-Apple test CA",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
    ]);
    dir.openssl(&[
        "req",
        "-new",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "leaf.key",
        "-out",
        "leaf.csr",
        "-subj",
        "/UID=pass.example.test/OU=TEAMTEST01/O=Test/CN=Temporary pass test",
    ]);
    dir.openssl(&[
        "x509",
        "-req",
        "-days",
        "1",
        "-in",
        "leaf.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-set_serial",
        "1234",
        "-out",
        "leaf.pem",
    ]);
    let draft = Draft {
        kind: Kind::Info,
        title: "Beispiel".into(),
        detail: "Prüfung".into(),
        location: String::new(),
        start: String::new(),
        note: String::new(),
    };
    #[cfg(windows)]
    let bytes = {
        let mut pfx = dir.openssl(&[
            "pkcs12",
            "-export",
            "-in",
            "leaf.pem",
            "-inkey",
            "leaf.key",
            "-passout",
            "pass:fixture",
            "-keypbe",
            "PBE-SHA1-3DES",
            "-certpbe",
            "PBE-SHA1-3DES",
            "-macalg",
            "SHA1",
        ]);
        let ca = dir.openssl(&["x509", "-in", "ca.pem", "-outform", "DER"]);
        super::signer::with_test_certificate(&mut pfx, &ca, draft).unwrap()
    };
    #[cfg(not(windows))]
    let bytes = {
        let issuer = super::Issuer {
            id: "test".into(),
            pass_type: "pass.example.test".into(),
            team: "TEAMTEST01".into(),
            organization: "Test".into(),
        };
        super::package(draft, &issuer, |manifest| {
            std::fs::write(dir.0.join("original.json"), manifest)?;
            Ok(dir.openssl(&[
                "cms",
                "-sign",
                "-binary",
                "-in",
                "original.json",
                "-signer",
                "leaf.pem",
                "-inkey",
                "leaf.key",
                "-certfile",
                "ca.pem",
                "-outform",
                "DER",
                "-md",
                "sha256",
            ]))
        })
        .unwrap()
    };
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    for file in ["manifest.json", "signature"] {
        let mut data = Vec::new();
        zip.by_name(file).unwrap().read_to_end(&mut data).unwrap();
        std::fs::write(dir.0.join(file), data).unwrap();
    }
    let verify = [
        "cms",
        "-verify",
        "-binary",
        "-inform",
        "DER",
        "-in",
        "signature",
        "-content",
        "manifest.json",
        "-CAfile",
        "ca.pem",
        "-purpose",
        "any",
    ];
    let manifest = std::fs::read(dir.0.join("manifest.json")).unwrap();
    assert_eq!(dir.openssl(&verify), manifest);
    let structure = String::from_utf8_lossy(&dir.openssl(&[
        "cms",
        "-cmsout",
        "-print",
        "-inform",
        "DER",
        "-in",
        "signature",
    ]))
    .into_owned();
    assert!(structure.contains("signingTime") && structure.contains("sha256"));
    assert!(structure.contains("eContent: <ABSENT>"));
    assert!(structure.matches("d.certificate:").count() >= 2);
    std::fs::write(dir.0.join("manifest.json"), b"{}").unwrap();
    assert!(!dir.run(&verify).status.success());
}
