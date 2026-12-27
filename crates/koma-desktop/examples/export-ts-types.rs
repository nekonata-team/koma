// Compile only the DTOs: the generator runs without Electron's N-API symbols.
#[path = "../src/desktop_types.rs"]
mod desktop_types;

fn main() -> std::io::Result<()> {
    use std::io::Write;
    std::io::stdout().write_all(desktop_types::export_desktop_ts_declarations().as_bytes())
}
