// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Claude starts `rytunes --mcp` to talk to the app (see mcp.rs).
    if std::env::args().any(|a| a == "--mcp") {
        rytunes_lib::run_mcp_bridge();
        return;
    }
    rytunes_lib::run()
}
