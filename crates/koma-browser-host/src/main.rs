use std::path::Path;

fn main() {
    let Some(workspace) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) else {
        eprintln!("Browser Host crate is not inside the Koma workspace");
        return;
    };
    // macOS で Browser Host が 2 つ目の Dock アイコンを出さないようにする
    makepad_app_browser_host::makepad_widgets::makepad_platform::set_menu_bar_app(true);
    makepad_app_browser_host::run_with_cef_workspace(workspace, "just setup");
}
