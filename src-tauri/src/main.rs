// Die ausgelieferte Desktop-App mit eingebetteter Oberfläche öffnet nur ihr Fenster.
#![cfg_attr(any(not(debug_assertions), not(dev)), windows_subsystem = "windows")]

fn main() {
    jarvis_lib::run()
}
