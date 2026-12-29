/// Legt die DLLs der KI-Engine (llama.dll, ggml*.dll und je Befehlssatz eine ggml-cpu-*.dll) nach
/// `engine-libs/` für das Installationsprogramm und neben die gebaute James.exe für `tauri dev` und Tests.
fn bundle_engine_libs() {
    use std::path::{Path, PathBuf};
    println!("cargo:rerun-if-env-changed=DEP_LLAMA_BACKENDS_DIR");
    let backends = PathBuf::from(
        std::env::var_os("DEP_LLAMA_BACKENDS_DIR")
            .expect("llama-cpp-sys-2 ohne dynamic-backends gebaut"),
    );
    let shared = backends.parent().unwrap().join("bin");
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let bundle = manifest.join("engine-libs");
    // OUT_DIR ist target/<profil>/build/<paket>/out; drei Ebenen höher liegt James.exe.
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let beside_exe = out.ancestors().nth(3).unwrap().to_path_buf();
    std::fs::create_dir_all(&bundle).expect("engine-libs anlegen");
    let dlls = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let found: Vec<PathBuf> = dlls(&backends).into_iter().chain(dlls(&shared)).collect();
    assert!(
        found.iter().any(|path| path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("ggml-cpu"))),
        "Keine ggml-cpu-*.dll in {}",
        backends.display()
    );
    for source in found {
        println!("cargo:rerun-if-changed={}", source.display());
        let name = source.file_name().unwrap();
        for target in [bundle.join(name), beside_exe.join(name)] {
            let same = std::fs::metadata(&target)
                .ok()
                .zip(std::fs::metadata(&source).ok())
                .is_some_and(|(a, b)| a.len() == b.len() && a.modified().ok() >= b.modified().ok());
            if !same {
                std::fs::copy(&source, &target).unwrap_or_else(|error| {
                    panic!(
                        "{} nach {} kopieren: {error}",
                        source.display(),
                        target.display()
                    )
                });
            }
        }
    }
}

fn main() {
    use std::io::Write;
    bundle_engine_libs();
    // Native Oberfläche: die .slint-Dateien werden beim Bauen zu Rust-Code.
    #[cfg(feature = "native-ui")]
    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent-dark".into()),
    )
    .expect("Slint-Oberfläche übersetzen");
    let planner = "products/Umzugskisten-Planer.html";
    println!("cargo:rerun-if-changed={planner}");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let archive = std::fs::File::create(output.join("Umzugskisten-Planer.zip")).unwrap();
    let mut zip = zip::ZipWriter::new(archive);
    zip.start_file(
        "Umzugskisten-Planer.html",
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(&std::fs::read(planner).unwrap()).unwrap();
    zip.finish().unwrap();

    let source = "google-client.local.json";
    println!("cargo:rerun-if-changed={source}");
    let client = match std::fs::read(source) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => b"{}".to_vec(),
        Err(error) => panic!("Google-Client-Konfiguration nicht lesbar: {error}"),
    };
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("google-client.json"), client).expect("Google-Client einbetten");

    // Eigenes Supabase-Projekt für Konten (Adresse und öffentlicher Schlüssel), nicht im Repository.
    let source = "supabase.local.json";
    println!("cargo:rerun-if-changed={source}");
    let project = match std::fs::read(source) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => b"{}".to_vec(),
        Err(error) => panic!("Supabase-Konfiguration nicht lesbar: {error}"),
    };
    std::fs::write(out.join("supabase.json"), project).expect("Supabase-Projekt einbetten");
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_bootstrap",
            "manage_earning_research",
            "calculate_paid_work",
            "save_settings",
            "set_secret",
            "check_api_key",
            "local_models",
            "local_download",
            "models_search",
            "models_details",
            "models_installed",
            "models_pull",
            "models_cancel",
            "models_delete",
            "models_loaded",
            "models_unload",
            "models_compress",
            "ollama_restart",
            "cinema_schedule",
            "ticket_search",
            "wallet_start",
            "wallet_active",
            "phone_pair",
            "phone_status",
            "phone_send",
            "phone_mail_pair",
            "phone_mail_send",
            "engine_models",
            "engine_download",
            "engine_delete",
            "engine_unload",
            "engine_compress",
            "cloud_status",
            "cloud_schema",
            "cloud_configure",
            "cloud_reset",
            "cloud_sign_up",
            "cloud_sign_in",
            "cloud_sign_in_google",
            "cloud_sign_out",
            "cloud_sync",
            "cloud_set_auto",
            "cloud_delete_account",
            "refresh_connectors",
            "check_connector",
            "screenshot_text",
            "connect_chatgpt",
            "disconnect_chatgpt",
            "chatgpt_models",
            "connect_google",
            "google_status",
            "check_google",
            "cancel_google_login",
            "disconnect_google",
            "wallet_options",
            "create_wallet_pass",
            "wallet_transfer_status",
            "cancel_wallet_transfer",
            "mini_windows",
            "mini_preview",
            "mini_step",
            "mini_cancel",
            "mini_dock",
            "start_live",
            "transcribe_audio",
            "stt_native_missing",
            "stt_native_import",
            "stt_native_prepare",
            "stt_native_recognize",
            "stt_native_keep",
            "stt_native_warm",
            "tts_native_missing",
            "tts_native_import",
            "tts_native_download",
            "tts_native_speak",
            "tts_native_warm",
            "tts_native_remove",
            "preview_voice",
            "synthesize_speech",
            "voice_server_status",
            "voice_server_install",
            "voice_server_start",
            "voice_server_speak",
            "list_memory",
            "delete_memory",
            "list_conversations",
            "open_conversation",
            "delete_conversation",
            "resolve_confirm",
            "extract_attachment",
            "preview_send_route",
            "send_message",
            "cancel_turn",
            "clear_history",
            "open_url",
            "window_minimize",
            "window_hide",
            "window_close",
            "window_toggle_maximize",
            "manage_autopilot",
            "manage_money_engine",
            "local_usage",
            "reset_local_usage",
            "stripe_overview",
            "warm_local_model",
            "list_reminders",
            "cancel_reminder",
            "flashcards_session",
            "flashcards_create",
            "flashcards_grade",
            "learn_mistakes",
            "telemetry_status",
            "telemetry_set",
            "telemetry_forget",
            "telemetry_track",
            "delete_skill",
            "memory_overview",
            "add_memory",
            "update_memory",
            "delete_episode",
            "clear_episodes",
            "delete_routine",
            "list_jobs",
            "cancel_job",
            "check_job_actions",
            "resolve_job_action",
            "retry_job",
        ]),
    ))
    .expect("Tauri permissions could not be generated");
}
