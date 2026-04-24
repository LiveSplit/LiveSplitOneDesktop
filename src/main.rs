#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod constants;
mod shared_layout;
mod skia_renderer;
mod windows;

fn main() -> livesplit_gui::GuiResult<()> {
    app::run()
}
