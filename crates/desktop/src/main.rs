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
    // Never panic on a broken database: a GUI app that dies before painting
    // leaves the user with no reason and no next step.
    let state = match services::open_app_state(&db_path) {
        Ok(state) => state,
        Err(e) => {
            tracing::error!("Failed to initialize database at {:?}: {:?}", db_path, e);
            eprintln!(
                "SmartClipboard Pro를 시작하지 못했습니다.\n데이터베이스를 열지 못했습니다: {:?}\n경로: {}\n권한·디스크 여유 공간을 확인한 뒤 다시 실행해 주세요. \
                 다른 폴더의 DB를 쓰려면 --data-dir <폴더> 로 지정할 수 있습니다.",
                db_path,
                e
            );
            std::process::exit(1);
        }
    };
    // An adjacent (working-directory) database is easy to mistake for lost
    // history when the launch folder changes, so say so once on the record,
    // not just in the log.
    if db_path != paths::resolve_app_data_dir().join("clipboard_history_v6.db") {
        let _ = commands.try_send(shell::Command::Notice(
            "작업 폴더 옆의 데이터베이스를 사용 중입니다. 실행 위치에 따라 다른 기록이 열릴 수 있습니다.".into(),
        ));
    }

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
