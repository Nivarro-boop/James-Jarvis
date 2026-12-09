fn main() {
    use std::io::Write;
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
            "disconnect_google",
            "start_live",
            "transcribe_audio",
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
