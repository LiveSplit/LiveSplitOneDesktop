//! Composes the desktop application and delegates startup to its runner.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod integrations;
mod layout;
mod localization;
mod platform;
mod storage;
mod timer;
mod ui;
mod workflows;

fn main() -> livesplit_gui::GuiResult<()> {
    app::run()
}
