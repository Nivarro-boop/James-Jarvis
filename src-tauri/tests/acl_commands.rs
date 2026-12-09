//! Prüft, dass jeder registrierte Befehl auch im ACL-Manifest und in der Capability steht.

use std::path::Path;

fn read(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_else(|e| panic!("{rel} nicht lesbar: {e}"))
}

fn handler_commands() -> Vec<String> {
    let lib = read("src/lib.rs");
    let start = lib
        .find("generate_handler![")
        .expect("generate_handler! fehlt")
        + 18;
    let end = start
        + lib[start..]
            .find(']')
            .expect("Ende von generate_handler! fehlt");
    lib[start..end]
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.rsplit("::").next().unwrap().trim().to_string())
        .collect()
}

#[test]
fn every_handler_command_is_allowed() {
    let build = read("build.rs");
    let cap = read("capabilities/default.json");
    let cmds = handler_commands();
    assert!(!cmds.is_empty());
    let mut missing = Vec::new();
    for c in &cmds {
        if !build.contains(&format!("\"{c}\"")) {
            missing.push(format!("build.rs: {c}"));
        }
        if !cap.contains(&format!("\"allow-{}\"", c.replace('_', "-"))) {
            missing.push(format!("capabilities/default.json: {c}"));
        }
    }
    assert!(missing.is_empty(), "Fehlende Befehle: {missing:?}");
}
