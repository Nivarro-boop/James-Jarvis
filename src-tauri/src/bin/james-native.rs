// James mit nativer Oberfläche (Slint), ohne WebView.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    jarvis_lib::run_native()
}
