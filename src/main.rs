mod app;
mod buffer;
mod config;
mod dialog;
mod filer;
mod fonts;
mod icon;
mod ipc;
mod macro_engine;
mod markdown;
mod print;
mod search;
mod session;
mod tray;

use app::{GuiChildOptions, LzEditorApp};
use config::AppConfig;
use eframe::egui;
use ipc::{BoundIpcListener, CliArgs, IpcCommand};
use session::SessionSnapshot;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tray::{TrayCommand, TrayHandle};

fn main() -> eframe::Result<()> {
    let cli = CliArgs::parse(std::env::args().skip(1));

    if cli.show_help {
        print!("{}", ipc::cli_help_text());
        return Ok(());
    }
    if cli.show_version {
        println!("lz-editor {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // Internal GUI child process spawned by the resident parent daemon
    if cli.gui_child {
        return run_gui_child_process(cli);
    }

    // Standalone macro / read-only invocation (`lz -r +Game game.def` or `-d ...`):
    // launch directly in an isolated window without merging into an existing TSR daemon session.
    if cli.has_standalone_macro_or_ro_opts() && !cli.daemon && !cli.toggle {
        let config = AppConfig::load();
        return run_gui_window(cli, config, None, GuiChildOptions::default());
    }

    // Single-instance check via Unix domain socket
    let socket_path = ipc::default_socket_path();
    let cwd = std::env::current_dir().ok();
    let forward_cmds = cli.to_ipc_commands(cwd.as_deref());
    if ipc::try_send_commands(&socket_path, &forward_cmds).unwrap_or(false) {
        return Ok(());
    }

    // Bind main socket before branching so concurrent launches forward to this instance
    let bound_ipc = BoundIpcListener::bind(socket_path.clone()).ok();
    let config = AppConfig::load();

    // Resident mode (`-z` / `--daemon` or persistent `resident_mode = true` in config):
    // Keep this parent process 100% headless (never initialize eframe / winit / Wayland / GL)
    // and spawn fresh `--gui-child` subprocesses on demand.
    if cli.daemon || config.resident_mode {
        run_resident_parent_daemon(cli, socket_path, bound_ipc);
        return Ok(());
    }

    // Non-resident standalone single-window mode
    run_gui_window(cli, config, bound_ipc, GuiChildOptions::default())
}

fn run_gui_child_process(cli: CliArgs) -> eframe::Result<()> {
    let bound_child_ipc = cli
        .child_sock
        .as_ref()
        .and_then(|sock| BoundIpcListener::bind(sock.clone()).ok());
    let config = AppConfig::load();
    let child_opts = GuiChildOptions {
        is_gui_child: true,
        parent_sock: cli.parent_sock.clone(),
        session_file: cli.session_file.clone(),
        open_new_buffer: cli.new_buffer,
        confirm_quit: cli.confirm_quit,
        ..Default::default()
    };
    run_gui_window(cli, config, bound_child_ipc, child_opts)
}

fn run_gui_window(
    cli: CliArgs,
    config: AppConfig,
    bound_ipc: Option<BoundIpcListener>,
    mut child_opts: GuiChildOptions,
) -> eframe::Result<()> {
    // Optional X11 / XWayland fallback for Wayland compositors
    if cli.x11 {
        std::env::set_var("WINIT_UNIX_BACKEND", "x11");
    }

    child_opts.read_only |= cli.read_only;
    if !cli.def_files.is_empty() {
        child_opts.def_files = cli.def_files;
    }
    if cli.startup_macro.is_some() {
        child_opts.startup_macro = cli.startup_macro;
    }

    let (font_defs, _loaded_font) = fonts::build_japanese_fonts();
    let initial_size = config::measure_window_inner_size_for_fonts(
        &font_defs,
        config.base_font_size,
        config.window_cols,
        config.window_rows,
    );
    let initial_files = cli.files;

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("lz-editor")
            .with_title("LZ Editor")
            .with_icon(Arc::new(icon::build_app_icon()))
            .with_inner_size([initial_size.x, initial_size.y])
            .with_min_inner_size([400.0, 300.0])
            .with_visible(true),
        ..Default::default()
    };

    eframe::run_native(
        "LZ Editor",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(LzEditorApp::new(
                cc,
                initial_files,
                config,
                font_defs,
                bound_ipc,
                child_opts,
            )))
        }),
    )
}

struct ActiveGuiChild {
    child: Child,
    child_sock: PathBuf,
}

fn reap_child_if_exited(active: &mut Option<ActiveGuiChild>) {
    let exited = match active {
        Some(ref mut ac) => matches!(ac.child.try_wait(), Ok(Some(_))),
        None => false,
    };
    if exited {
        if let Some(ac) = active.take() {
            let _ = fs::remove_file(&ac.child_sock);
        }
    }
}

/// Ask the running `--gui-child` process to persist its editor session and exit(0),
/// waiting briefly for clean termination and falling back to kill if unresponsive.
fn stop_gui_child_gracefully(active: &mut Option<ActiveGuiChild>) {
    reap_child_if_exited(active);
    let Some(mut ac) = active.take() else {
        return;
    };

    let mut sent = false;
    let connect_deadline = Instant::now() + Duration::from_millis(450);
    while Instant::now() < connect_deadline {
        if matches!(ac.child.try_wait(), Ok(Some(_))) {
            let _ = fs::remove_file(&ac.child_sock);
            return;
        }
        if ipc::try_send_commands(&ac.child_sock, &[IpcCommand::Hide]).unwrap_or(false) {
            sent = true;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }

    if sent {
        let exit_deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < exit_deadline {
            if matches!(ac.child.try_wait(), Ok(Some(_))) {
                let _ = fs::remove_file(&ac.child_sock);
                return;
            }
            thread::sleep(Duration::from_millis(15));
        }
    }

    let _ = ac.child.kill();
    let _ = ac.child.wait();
    let _ = fs::remove_file(&ac.child_sock);
}

#[allow(clippy::too_many_arguments)]
fn spawn_gui_child(
    parent_sock: &Path,
    session_file: &Path,
    seq: &mut u64,
    use_x11: bool,
    queued_files: &mut Vec<PathBuf>,
    open_new_buffer: bool,
    confirm_quit: bool,
) -> Option<ActiveGuiChild> {
    let exe = std::env::current_exe().ok()?;
    *seq = seq.wrapping_add(1);
    let child_sock = ipc::child_socket_path_for(parent_sock, *seq);
    let _ = fs::remove_file(&child_sock);

    let mut cmd = Command::new(exe);
    cmd.arg("--gui-child")
        .arg("--parent-sock")
        .arg(parent_sock)
        .arg("--child-sock")
        .arg(&child_sock)
        .arg("--session-file")
        .arg(session_file);

    if use_x11 {
        cmd.arg("--x11");
    }
    if open_new_buffer {
        cmd.arg("--new-buffer");
    }
    if confirm_quit {
        cmd.arg("--confirm-quit");
    }
    if !queued_files.is_empty() {
        cmd.arg("--");
        for file in queued_files.drain(..) {
            cmd.arg(file);
        }
    }

    let child = cmd.spawn().ok()?;
    Some(ActiveGuiChild { child, child_sock })
}

fn resolve_cli_files(files: Vec<PathBuf>) -> Vec<PathBuf> {
    let cwd = std::env::current_dir().ok();
    files
        .into_iter()
        .map(|f| {
            if f.is_absolute() {
                f
            } else if let Some(ref base) = cwd {
                base.join(f)
            } else {
                f
            }
        })
        .collect()
}

fn run_resident_parent_daemon(
    cli: CliArgs,
    socket_path: PathBuf,
    bound_ipc: Option<BoundIpcListener>,
) {
    let handed_off_session = cli.session_file.is_some();
    let session_file = cli
        .session_file
        .clone()
        .unwrap_or_else(|| session::session_path_for_socket(&socket_path));
    if !handed_off_session {
        // Fresh cold start: discard any stale session snapshot left by an old crash
        let _ = fs::remove_file(&session_file);
    }

    let use_x11 = cli.x11;
    let mut queued_files = resolve_cli_files(cli.files);
    let (wake_tx, wake_rx) = mpsc::channel::<()>();

    let ipc_wake = wake_tx.clone();
    let ipc_handle = bound_ipc.map(|listener| {
        listener.spawn(move || {
            let _ = ipc_wake.send(());
        })
    });

    let mut tray_handle = match TrayHandle::spawn(wake_tx) {
        Ok(handle) => Some(handle),
        Err(err) => {
            eprintln!("lz: warning: failed to initialize system tray icon: {err}");
            None
        }
    };
    let mut active_child: Option<ActiveGuiChild> = None;
    let mut spawn_seq: u64 = 0;

    // Launch GUI child immediately unless `-z` / `--daemon` was requested without `--toggle`
    let launch_initially = !cli.daemon || cli.toggle;
    if launch_initially {
        active_child = spawn_gui_child(
            &socket_path,
            &session_file,
            &mut spawn_seq,
            use_x11,
            &mut queued_files,
            false,
            false,
        );
    }

    let mut should_quit_daemon = false;

    while !should_quit_daemon {
        reap_child_if_exited(&mut active_child);

        // 1. Process system tray actions
        if let Some(ref tray) = tray_handle {
            while let Some(tcmd) = tray.try_recv() {
                reap_child_if_exited(&mut active_child);
                match tcmd {
                    TrayCommand::Toggle => {
                        if active_child.is_some() {
                            stop_gui_child_gracefully(&mut active_child);
                        } else {
                            active_child = spawn_gui_child(
                                &socket_path,
                                &session_file,
                                &mut spawn_seq,
                                use_x11,
                                &mut queued_files,
                                false,
                                false,
                            );
                        }
                    }
                    TrayCommand::NewBuffer => {
                        if active_child.is_some() {
                            stop_gui_child_gracefully(&mut active_child);
                        }
                        active_child = spawn_gui_child(
                            &socket_path,
                            &session_file,
                            &mut spawn_seq,
                            use_x11,
                            &mut queued_files,
                            true,
                            false,
                        );
                    }
                    TrayCommand::ForceQuit => {
                        if active_child.is_some() {
                            stop_gui_child_gracefully(&mut active_child);
                        }
                        let has_dirty = SessionSnapshot::load(&session_file)
                            .map(|s| s.has_any_dirty_buffer())
                            .unwrap_or(false);
                        if has_dirty {
                            active_child = spawn_gui_child(
                                &socket_path,
                                &session_file,
                                &mut spawn_seq,
                                use_x11,
                                &mut queued_files,
                                false,
                                true,
                            );
                        } else {
                            should_quit_daemon = true;
                        }
                    }
                }
            }
        }

        if should_quit_daemon {
            break;
        }

        // 2. Process Unix domain socket IPC commands (external CLI & child notifications)
        if let Some(ref ipc) = ipc_handle {
            let mut batch = Vec::new();
            while let Some(icmd) = ipc.try_recv() {
                batch.push(icmd);
            }

            let mut added_file_in_batch = false;
            for icmd in batch {
                reap_child_if_exited(&mut active_child);
                match icmd {
                    IpcCommand::Open(path) => {
                        queued_files.push(path);
                        added_file_in_batch = true;
                    }
                    IpcCommand::Show => {
                        if active_child.is_some() {
                            stop_gui_child_gracefully(&mut active_child);
                        }
                        active_child = spawn_gui_child(
                            &socket_path,
                            &session_file,
                            &mut spawn_seq,
                            use_x11,
                            &mut queued_files,
                            false,
                            false,
                        );
                        added_file_in_batch = false;
                    }
                    IpcCommand::Toggle => {
                        if active_child.is_some() && !added_file_in_batch {
                            stop_gui_child_gracefully(&mut active_child);
                        } else {
                            if active_child.is_some() {
                                stop_gui_child_gracefully(&mut active_child);
                            }
                            active_child = spawn_gui_child(
                                &socket_path,
                                &session_file,
                                &mut spawn_seq,
                                use_x11,
                                &mut queued_files,
                                false,
                                false,
                            );
                        }
                        added_file_in_batch = false;
                    }
                    IpcCommand::NewBuffer => {
                        if active_child.is_some() {
                            stop_gui_child_gracefully(&mut active_child);
                        }
                        active_child = spawn_gui_child(
                            &socket_path,
                            &session_file,
                            &mut spawn_seq,
                            use_x11,
                            &mut queued_files,
                            true,
                            false,
                        );
                    }
                    IpcCommand::Hide => {
                        stop_gui_child_gracefully(&mut active_child);
                    }
                    IpcCommand::ChildHidden => {
                        // Child already wrote session file and is calling exit(0); reap promptly
                        if let Some(ref mut ac) = active_child {
                            let deadline = Instant::now() + Duration::from_millis(300);
                            while Instant::now() < deadline {
                                if matches!(ac.child.try_wait(), Ok(Some(_))) {
                                    break;
                                }
                                thread::sleep(Duration::from_millis(10));
                            }
                        }
                        reap_child_if_exited(&mut active_child);
                    }
                    IpcCommand::ForceQuit => {
                        if active_child.is_some() {
                            stop_gui_child_gracefully(&mut active_child);
                        }
                        let has_dirty = SessionSnapshot::load(&session_file)
                            .map(|s| s.has_any_dirty_buffer())
                            .unwrap_or(false);
                        if has_dirty {
                            active_child = spawn_gui_child(
                                &socket_path,
                                &session_file,
                                &mut spawn_seq,
                                use_x11,
                                &mut queued_files,
                                false,
                                true,
                            );
                        } else {
                            should_quit_daemon = true;
                        }
                    }
                    IpcCommand::QuitDaemon => {
                        should_quit_daemon = true;
                    }
                }
            }
        }

        if should_quit_daemon {
            break;
        }

        let _ = wake_rx.recv_timeout(Duration::from_millis(50));
    }

    // Full shutdown: ensure GUI child has exited, remove session & socket, and unregister tray SNI
    if let Some(mut ac) = active_child.take() {
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            if matches!(ac.child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if matches!(ac.child.try_wait(), Ok(None)) {
            let _ = ac.child.kill();
            let _ = ac.child.wait();
        }
        let _ = fs::remove_file(&ac.child_sock);
    }
    let _ = fs::remove_file(&session_file);
    drop(ipc_handle);
    if let Some(mut tray) = tray_handle.take() {
        tray.shutdown();
    }
}
