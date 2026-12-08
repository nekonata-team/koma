use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(workspace) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) else {
        eprintln!("CEF fetch crate is not inside the Koma workspace");
        return ExitCode::FAILURE;
    };
    makepad_cef_fetch::run_from_workspace(workspace)
}
