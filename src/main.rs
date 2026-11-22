#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
mod app_icon;
mod appearance;
mod application_menu;
mod auto_splitter_catalog;
mod browser;
mod cleaning_workflow;
mod config;
mod constants;
mod document;
mod document_images;
mod file_dialog;
mod file_replacement;
mod hotkey;
mod integrations;
mod layout_fonts;
mod localization;
mod platform;
mod run_workflow;
mod scene_renderer;
mod shared_layout;
mod speedrun_com;
mod storage;
mod the_run;
mod timer;
mod timer_command_sink;
mod window_commands;
mod windows;

fn main() -> livesplit_gui::GuiResult<()> {
    app::run()
}
