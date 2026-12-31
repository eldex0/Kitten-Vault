#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod csv_store;
mod desktop;
mod hello;
mod hotkey;
mod i18n;
mod icons;
mod options;
mod rtl;
mod self_test;
mod session;
mod shortcuts;
mod theme;
mod update;
mod window_state;

use std::{ffi::OsStr, path::PathBuf};

use kitten_vault::audit;

use eframe::egui;

fn start_path() -> std::io::Result<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    if let Some(arg) = args.next() {
        return match (arg.as_os_str(), args.next(), args.next()) {
            (flag, Some(directory), None) if flag == OsStr::new("--data-dir") => {
                let directory = PathBuf::from(directory);
                std::fs::create_dir_all(&directory)?;
                Ok(directory.join("kitten.pmvault"))
            }
            (_, None, None) => Ok(PathBuf::from(arg)),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Utilisation : kitten-vault [--data-dir DOSSIER | FICHIER]",
            )),
        };
    }
    let executable = std::env::current_exe()?;
    let root = executable
        .parent()
        .expect("L’exécutable a un dossier parent.");
    let directory = if root.join("installed.mode").is_file() {
        let local = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| std::io::Error::other("LOCALAPPDATA est absent."))?;
        PathBuf::from(local)
            .join("Open Kitten")
            .join("Kitten Vault")
            .join("data")
    } else {
        root.join("data")
    };
    std::fs::create_dir_all(&directory)?;
    Ok(directory.join("kitten.pmvault"))
}

fn main() -> eframe::Result<()> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--self-test") {
        let output = args.get(1).map(PathBuf::from);
        let (ok, report) = self_test::run(output.as_deref());
        println!("{report}");
        std::process::exit(if ok { 0 } else { 1 });
    }
    update::register_running_app();
    update::cleanup();
    kitten_vault::diagnostics::log(
        "startup",
        &format!("version={} args={}", env!("CARGO_PKG_VERSION"), args.len()),
    );
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        kitten_vault::diagnostics::log("panic", &info.to_string());
        default_hook(info);
    }));
    let path = start_path();
    if let Err(error) = &path {
        kitten_vault::diagnostics::log("startup_path_error", &error.to_string());
    } else if let Ok(path) = &path {
        kitten_vault::diagnostics::log("vault_path", &path.display().to_string());
    }
    let saved_window = path
        .as_ref()
        .ok()
        .and_then(|path| window_state::load(&window_state::path_for(path)));
    let mut viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_inner_size([1120.0, 780.0])
        .with_min_inner_size([760.0, 580.0]);
    if let Some(state) = saved_window {
        viewport = viewport
            .with_inner_size([state.width, state.height])
            .with_position([state.x, state.y]);
    }
    eframe::run_native(
        "Kitten Vault",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |creation| Ok(Box::new(desktop::Desktop::new(path, &creation.egui_ctx)))),
    )
}
