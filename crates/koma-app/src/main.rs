mod app;
#[cfg(feature = "bench")]
mod bench;
mod runtime;

use app::App;
pub use makepad_widgets;
use makepad_widgets::*;

app_main!(App, font_set: System);
