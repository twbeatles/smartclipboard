// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod format;
mod icons;
mod jobs;
mod main_window;
mod mini;
mod saver;
mod shell;
mod theme;
mod transform;
mod trash;
mod vault;
mod widgets;
mod win32;

use gpui_kit::QuitMode;
use smartclipboard_core::{cli, paths, services};

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    if let Some(code) = cli::run_helper_mode(&argv) {
        std::process::exit(code);
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let (commands, inbox) = async_channel::unbounded();
    let Some(instance) = win32::SingleInstance::acquire() else {
        tracing::info!("Another instance is running - asked it to show its window");
        return;
    };
    let _ = commands.try_send(shell::Command::ShowWindow);
    {
        let commands = commands.clone();
        instance.on_second_launch(move || {
            let _ = commands.try_send(shell::Command::ShowWindow);
        });
    }

    let db_path = paths::resolve_db_path();
    tracing::info!("Connecting to SQLite database at: {:?}", db_path);
    let state = services::open_app_state(&db_path).expect("Failed to initialize database");

    gpui_kit::application()
        .with_assets(icons::AppAssets)
        // Tray app: closing windows never quits; the tray menu does.
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            theme::init(&state, cx);
            main_window::init(cx);
            shell::start(state, commands, inbox, cx);
        });
}
