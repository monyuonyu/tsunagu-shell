#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
fn main() {
    tsunagu_host::start(std::env::args().skip(1).collect(), "")
}
