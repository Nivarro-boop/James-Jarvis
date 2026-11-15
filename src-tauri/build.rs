fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_bootstrap",
            "save_settings",
            "set_secret",
            "connect_chatgpt",
            "disconnect_chatgpt",
            "chatgpt_models",
            "connect_google",
            "disconnect_google",
            "transcribe_audio",
            "synthesize_speech",
            "list_memory",
            "delete_memory",
            "resolve_confirm",
            "send_message",
            "cancel_turn",
            "clear_history",
            "open_url",
            "window_minimize",
            "window_hide",
            "window_close",
        ]),
    ))
    .expect("Tauri permissions could not be generated");
}
