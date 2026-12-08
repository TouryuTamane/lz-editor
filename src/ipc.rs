use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    Open(PathBuf),
    Show,
    Toggle,
    NewBuffer,
    Hide,
    ForceQuit,
    ChildHidden,
    QuitDaemon,
}

impl IpcCommand {
    pub fn to_wire_line(&self) -> String {
        match self {
            IpcCommand::Open(path) => format!("OPEN {}", path.to_string_lossy()),
            IpcCommand::Show => "SHOW".to_string(),
            IpcCommand::Toggle => "TOGGLE".to_string(),
            IpcCommand::NewBuffer => "NEW_BUFFER".to_string(),
            IpcCommand::Hide => "HIDE".to_string(),
            IpcCommand::ForceQuit => "FORCE_QUIT".to_string(),
            IpcCommand::ChildHidden => "CHILD_HIDDEN".to_string(),
            IpcCommand::QuitDaemon => "QUIT_DAEMON".to_string(),
        }
    }

    pub fn parse_wire_line(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.eq_ignore_ascii_case("SHOW") {
            return Some(IpcCommand::Show);
        }
        if trimmed.eq_ignore_ascii_case("TOGGLE") {
            return Some(IpcCommand::Toggle);
        }
        if trimmed.eq_ignore_ascii_case("NEW_BUFFER") {
            return Some(IpcCommand::NewBuffer);
        }
        if trimmed.eq_ignore_ascii_case("HIDE") {
            return Some(IpcCommand::Hide);
        }
        if trimmed.eq_ignore_ascii_case("FORCE_QUIT") {
            return Some(IpcCommand::ForceQuit);
        }
        if trimmed.eq_ignore_ascii_case("CHILD_HIDDEN") {
            return Some(IpcCommand::ChildHidden);
        }
        if trimmed.eq_ignore_ascii_case("QUIT_DAEMON") {
            return Some(IpcCommand::QuitDaemon);
        }
        if let Some(rest) = trimmed
            .strip_prefix("OPEN ")
            .or_else(|| trimmed.strip_prefix("open "))
        {
            let path_str = rest.trim();
            if !path_str.is_empty() {
                return Some(IpcCommand::Open(PathBuf::from(path_str)));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliArgs {
    pub daemon: bool,
    pub toggle: bool,
    pub x11: bool,
    pub read_only: bool,
    pub def_files: Vec<PathBuf>,
    pub startup_macro: Option<String>,
    pub show_help: bool,
    pub show_version: bool,
    pub files: Vec<PathBuf>,
    // Internal flags used between the resident parent daemon and `--gui-child` process
    pub gui_child: bool,
    pub parent_sock: Option<PathBuf>,
    pub child_sock: Option<PathBuf>,
    pub session_file: Option<PathBuf>,
    pub new_buffer: bool,
    pub confirm_quit: bool,
}

impl CliArgs {
    pub fn parse<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut parsed = Self::default();
        let mut positional_only = false;
        let mut positional_defs: Vec<PathBuf> = Vec::new();
        let mut iter = args.into_iter();

        while let Some(raw) = iter.next() {
            let arg = raw.as_ref();
            if positional_only {
                parsed.files.push(PathBuf::from(arg));
                continue;
            }
            match arg {
                "--" => positional_only = true,
                "-z" | "--daemon" => parsed.daemon = true,
                "--toggle" => parsed.toggle = true,
                "--x11" => parsed.x11 = true,
                "-r" | "--read-only" => parsed.read_only = true,
                "-d" | "--def" => {
                    if let Some(val) = iter.next() {
                        parsed.def_files.push(PathBuf::from(val.as_ref()));
                    }
                }
                "-h" | "--help" => parsed.show_help = true,
                "-V" | "--version" => parsed.show_version = true,
                "--gui-child" => parsed.gui_child = true,
                "--new-buffer" => parsed.new_buffer = true,
                "--confirm-quit" => parsed.confirm_quit = true,
                "--parent-sock" => {
                    if let Some(val) = iter.next() {
                        parsed.parent_sock = Some(PathBuf::from(val.as_ref()));
                    }
                }
                "--child-sock" => {
                    if let Some(val) = iter.next() {
                        parsed.child_sock = Some(PathBuf::from(val.as_ref()));
                    }
                }
                "--session-file" => {
                    if let Some(val) = iter.next() {
                        parsed.session_file = Some(PathBuf::from(val.as_ref()));
                    }
                }
                other if other.starts_with("-d") && other.len() > 2 && !other.starts_with("--") => {
                    parsed.def_files.push(PathBuf::from(&other[2..]));
                }
                other if other.starts_with('+') && other.len() > 1 => {
                    parsed.startup_macro = Some(other[1..].to_string());
                }
                other => {
                    let p = PathBuf::from(other);
                    let is_def = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("def"));
                    if is_def {
                        parsed.def_files.push(p.clone());
                        positional_defs.push(p);
                    } else {
                        parsed.files.push(p);
                    }
                }
            }
        }

        // If a `.def` file was passed positionally without `+Macro` and without any other files
        // (e.g. `lz VZ.DEF`), also open it in the editor buffer so the user can view/edit it.
        if !positional_defs.is_empty() && parsed.startup_macro.is_none() && parsed.files.is_empty()
        {
            parsed.files.extend(positional_defs);
        }

        parsed
    }

    /// Returns `true` when standalone macro or read-only flags were specified on the command line
    /// (`-d`, `.def`, `+Macro`, or `-r`), which should run in a dedicated window rather than
    /// merging into an existing background TSR resident session.
    pub fn has_standalone_macro_or_ro_opts(&self) -> bool {
        self.read_only || !self.def_files.is_empty() || self.startup_macro.is_some()
    }

    /// Build the IPC commands to forward when another `lz` instance is already running.
    pub fn to_ipc_commands(&self, cwd: Option<&Path>) -> Vec<IpcCommand> {
        let mut cmds = Vec::new();
        for f in &self.files {
            let resolved = if f.is_absolute() {
                f.clone()
            } else if let Some(base) = cwd {
                base.join(f)
            } else {
                f.clone()
            };
            cmds.push(IpcCommand::Open(resolved));
        }

        if self.toggle {
            cmds.push(IpcCommand::Toggle);
        } else if !self.daemon {
            cmds.push(IpcCommand::Show);
        }
        cmds
    }
}

pub fn cli_help_text() -> String {
    format!(
        "LZ Editor v{}\n\
         \n\
         Usage:\n\
         \x20 lz [OPTIONS] [+<MACRO>] [FILE...]\n\
         \n\
         Options:\n\
         \x20 -d, --def <FILE.DEF>  Load VZ macro definition (.DEF) file\n\
         \x20 +<NAME|NUM>           Auto-run macro by title or number on startup (e.g. +Game, +80)\n\
         \x20 -r, --read-only       Start in read-only mode (prevents accidental disk overwrites)\n\
         \x20 -z, --daemon          Start hidden in background TSR resident mode\n\
         \x20 --toggle              Toggle window visibility if running, or launch normally\n\
         \x20 --x11                 Force X11 / XWayland backend (sets WINIT_UNIX_BACKEND=x11)\n\
         \x20 -h, --help            Show this help message and exit\n\
         \x20 -V, --version         Show version information and exit\n",
        env!("CARGO_PKG_VERSION")
    )
}

/// Resolve the per-user Unix domain socket path:
/// `$XDG_RUNTIME_DIR/lz-editor.sock` when available, otherwise `/tmp/lz-editor-$USER.sock`.
pub fn default_socket_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = PathBuf::from(runtime_dir);
        if !dir.as_os_str().is_empty() && dir.is_dir() {
            return dir.join("lz-editor.sock");
        }
    }
    let user = std::env::var("USER")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| "user".to_string());
    let safe_user: String = user
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    PathBuf::from(format!("/tmp/lz-editor-{safe_user}.sock"))
}

/// Derive a dedicated control socket path for a spawned `--gui-child` process.
pub fn child_socket_path_for(parent_socket: &Path, seq: u64) -> PathBuf {
    let parent_pid = std::process::id();
    parent_socket.with_extension(format!("child-{parent_pid}-{seq}.sock"))
}

/// Try to connect to an existing `lz` instance and forward `commands`.
/// Returns `Ok(true)` if an existing instance accepted the connection,
/// `Ok(false)` if no live instance is listening on `socket_path`.
pub fn try_send_commands(socket_path: &Path, commands: &[IpcCommand]) -> io::Result<bool> {
    let mut stream = match UnixStream::connect(socket_path) {
        Ok(s) => s,
        Err(e) => match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => return Ok(false),
            _ => return Ok(false),
        },
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    for cmd in commands {
        writeln!(stream, "{}", cmd.to_wire_line())?;
    }
    stream.flush()?;
    Ok(true)
}

/// Bound Unix domain socket waiting to be handed off to the app's background listener thread.
pub struct BoundIpcListener {
    socket_path: PathBuf,
    listener: UnixListener,
}

impl BoundIpcListener {
    /// Bind a new listener at `socket_path`, removing any stale socket file first.
    pub fn bind(socket_path: PathBuf) -> io::Result<Self> {
        if socket_path.exists() {
            let _ = fs::remove_file(&socket_path);
        }
        if let Some(parent) = socket_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let listener = UnixListener::bind(&socket_path)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            socket_path,
            listener,
        })
    }

    /// Spawn a lightweight background thread that reads commands and notifies `on_message`.
    pub fn spawn<F>(self, on_message: F) -> IpcHandle
    where
        F: Fn() + Send + 'static,
    {
        let (tx, rx): (Sender<IpcCommand>, Receiver<IpcCommand>) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let socket_path = self.socket_path;
        let listener = self.listener;

        thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let reader = BufReader::new(stream);
                        for line in reader.lines().map_while(Result::ok) {
                            if let Some(cmd) = IpcCommand::parse_wire_line(&line) {
                                if tx.send(cmd).is_ok() {
                                    on_message();
                                }
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(50));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });

        IpcHandle {
            socket_path,
            rx,
            stop,
        }
    }
}

/// Active IPC receiver handle owned by `LzEditorApp`. Removes the socket file on drop.
pub struct IpcHandle {
    socket_path: PathBuf,
    rx: Receiver<IpcCommand>,
    stop: Arc<AtomicBool>,
}

impl IpcHandle {
    pub fn try_recv(&self) -> Option<IpcCommand> {
        self.rx.try_recv().ok()
    }
}

impl Drop for IpcHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_file(&self.socket_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ipc_command_wire_roundtrip_and_parsing() {
        let open_cmd = IpcCommand::Open(PathBuf::from("/tmp/hello world/test.md"));
        assert_eq!(open_cmd.to_wire_line(), "OPEN /tmp/hello world/test.md");
        assert_eq!(
            IpcCommand::parse_wire_line(&open_cmd.to_wire_line()),
            Some(open_cmd)
        );

        assert_eq!(IpcCommand::parse_wire_line("SHOW"), Some(IpcCommand::Show));
        assert_eq!(
            IpcCommand::parse_wire_line("  show \r\n"),
            Some(IpcCommand::Show)
        );
        assert_eq!(
            IpcCommand::parse_wire_line("TOGGLE"),
            Some(IpcCommand::Toggle)
        );
        assert_eq!(
            IpcCommand::parse_wire_line("open /etc/hosts"),
            Some(IpcCommand::Open(PathBuf::from("/etc/hosts")))
        );
        for cmd in [
            IpcCommand::NewBuffer,
            IpcCommand::Hide,
            IpcCommand::ForceQuit,
            IpcCommand::ChildHidden,
            IpcCommand::QuitDaemon,
        ] {
            assert_eq!(IpcCommand::parse_wire_line(&cmd.to_wire_line()), Some(cmd));
        }

        assert_eq!(IpcCommand::parse_wire_line("OPEN   "), None);
        assert_eq!(IpcCommand::parse_wire_line(""), None);
        assert_eq!(IpcCommand::parse_wire_line("UNKNOWN"), None);
    }

    #[test]
    fn test_cli_args_parsing_and_ipc_forwarding() {
        let args = CliArgs::parse(["-z", "notes.md"]);
        assert!(args.daemon);
        assert!(!args.toggle);
        assert_eq!(args.files, vec![PathBuf::from("notes.md")]);
        assert_eq!(
            args.to_ipc_commands(Some(Path::new("/home/test"))),
            vec![IpcCommand::Open(PathBuf::from("/home/test/notes.md"))]
        );

        let toggle_args = CliArgs::parse(["--toggle"]);
        assert!(toggle_args.toggle);
        assert!(!toggle_args.daemon);
        assert_eq!(
            toggle_args.to_ipc_commands(None),
            vec![IpcCommand::Toggle]
        );

        let normal_args = CliArgs::parse(["--daemon", "--toggle", "/abs/a.txt"]);
        assert!(normal_args.daemon);
        assert!(normal_args.toggle);
        assert_eq!(
            normal_args.to_ipc_commands(Some(Path::new("/work"))),
            vec![
                IpcCommand::Open(PathBuf::from("/abs/a.txt")),
                IpcCommand::Toggle
            ]
        );

        let plain = CliArgs::parse(["file.rs"]);
        assert!(!plain.x11);
        assert_eq!(
            plain.to_ipc_commands(Some(Path::new("/work"))),
            vec![
                IpcCommand::Open(PathBuf::from("/work/file.rs")),
                IpcCommand::Show
            ]
        );

        let x11_args = CliArgs::parse(["--x11", "-z", "notes.md"]);
        assert!(x11_args.x11);
        assert!(x11_args.daemon);
        assert_eq!(x11_args.files, vec![PathBuf::from("notes.md")]);

        let child_args = CliArgs::parse([
            "--gui-child",
            "--parent-sock",
            "/tmp/parent.sock",
            "--child-sock",
            "/tmp/child.sock",
            "--session-file",
            "/tmp/lz.session",
            "--new-buffer",
            "--confirm-quit",
            "extra.txt",
        ]);
        assert!(child_args.gui_child);
        assert_eq!(child_args.parent_sock, Some(PathBuf::from("/tmp/parent.sock")));
        assert_eq!(child_args.child_sock, Some(PathBuf::from("/tmp/child.sock")));
        assert_eq!(
            child_args.session_file,
            Some(PathBuf::from("/tmp/lz.session"))
        );
        assert!(child_args.new_buffer);
        assert!(child_args.confirm_quit);
        assert_eq!(child_args.files, vec![PathBuf::from("extra.txt")]);
    }

    #[test]
    fn test_cli_macro_def_and_readonly_args() {
        // Classic `vz -r +Game game.def` style
        let vz_style = CliArgs::parse(["-r", "+Game", "GAME.DEF"]);
        assert!(vz_style.read_only);
        assert_eq!(vz_style.startup_macro.as_deref(), Some("Game"));
        assert_eq!(vz_style.def_files, vec![PathBuf::from("GAME.DEF")]);
        assert!(
            vz_style.files.is_empty(),
            "when +Macro is given, positional .DEF should not clutter buffer list"
        );
        assert!(vz_style.has_standalone_macro_or_ro_opts());

        // `-d <path.def>` + `-d<attached.def>` + `+80` + target text file
        let explicit_d = CliArgs::parse(["-d", "VZ.DEF", "-dTOOL.DEF", "+80", "memo.txt"]);
        assert_eq!(
            explicit_d.def_files,
            vec![PathBuf::from("VZ.DEF"), PathBuf::from("TOOL.DEF")]
        );
        assert_eq!(explicit_d.startup_macro.as_deref(), Some("80"));
        assert_eq!(explicit_d.files, vec![PathBuf::from("memo.txt")]);

        // Editing a `.DEF` file directly without `+Macro` (`lz VZ.DEF`) loads macros AND opens it in buffer
        let edit_def = CliArgs::parse(["VZ.DEF"]);
        assert_eq!(edit_def.def_files, vec![PathBuf::from("VZ.DEF")]);
        assert_eq!(edit_def.files, vec![PathBuf::from("VZ.DEF")]);
    }

    #[test]
    fn test_unix_socket_send_and_receive() {
        let sock_path = std::env::temp_dir().join(format!(
            "lz-editor-ipc-test-{}-{}.sock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));

        // Before bind, try_send_commands returns Ok(false)
        assert!(!try_send_commands(&sock_path, &[IpcCommand::Show]).unwrap());

        let notified = Arc::new(AtomicBool::new(false));
        let notified_bg = Arc::clone(&notified);
        let bound = BoundIpcListener::bind(sock_path.clone()).unwrap();
        let handle = bound.spawn(move || {
            notified_bg.store(true, Ordering::SeqCst);
        });

        let sent = try_send_commands(
            &sock_path,
            &[
                IpcCommand::Open(PathBuf::from("/tmp/sample.rs")),
                IpcCommand::Toggle,
            ],
        )
        .unwrap();
        assert!(sent);

        // Wait briefly for the background thread to deliver commands
        let mut received = Vec::new();
        for _ in 0..40 {
            while let Some(cmd) = handle.try_recv() {
                received.push(cmd);
            }
            if received.len() >= 2 {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        assert_eq!(
            received,
            vec![
                IpcCommand::Open(PathBuf::from("/tmp/sample.rs")),
                IpcCommand::Toggle
            ]
        );
        assert!(notified.load(Ordering::SeqCst));

        drop(handle);
        assert!(!sock_path.exists());
    }
}
