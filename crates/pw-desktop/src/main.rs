//! The desktop client's binary.
//!
//! Everything of substance is in the library next door; this file is the
//! program that starts it.

#![cfg_attr(windows, windows_subsystem = "windows")]

use pw_desktop::{mark_process_start, run, Args, USAGE};

/// What this invocation is for. Console output is only meaningful for the
/// command-line faces; an ordinary launch is a GUI application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invocation {
    Help,
    Version,
    ParseError,
    Run {
        dump: bool,
        list_displays: bool,
        capture: bool,
        list_extensions: bool,
    },
}

/// Whether this invocation prints something a person needs to read.
///
/// With the Windows GUI subsystem the process has no console attached, so the
/// console has to be attached before the first print. The decision is kept
/// pure so the Linux tests can assert every branch without opening a console.
fn needs_console(invocation: Invocation) -> bool {
    match invocation {
        Invocation::Help | Invocation::Version | Invocation::ParseError => true,
        Invocation::Run {
            dump,
            list_displays,
            capture,
            list_extensions,
        } => dump || list_displays || capture || list_extensions,
    }
}

/// Attach a GUI-subsystem process to the console that started it.
///
/// `AttachConsole` alone is not enough: Rust's std asks Windows for the
/// standard handles again on every write/lock, but the inherited handles are
/// invalid in a GUI-subsystem process. Reopening CONOUT$/CONIN$ and setting
/// them as the standard handles makes `println!`/`eprintln!` work again.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        AttachConsole, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE,
    };

    unsafe {
        // A failure means there is no parent console (for example a launch
        // from Explorer) or the process already has one; in both cases the
        // CreateFileW calls below decide whether there is anything to use.
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);

        let open = |name: windows_sys::core::PCWSTR, access| -> HANDLE {
            CreateFileW(
                name,
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };

        let stdout = open(windows_sys::w!("CONOUT$"), FILE_GENERIC_WRITE);
        if stdout != INVALID_HANDLE_VALUE {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, stdout);
        }
        let stderr = open(windows_sys::w!("CONOUT$"), FILE_GENERIC_WRITE);
        if stderr != INVALID_HANDLE_VALUE {
            let _ = SetStdHandle(STD_ERROR_HANDLE, stderr);
        }
        let stdin = open(windows_sys::w!("CONIN$"), FILE_GENERIC_READ);
        if stdin != INVALID_HANDLE_VALUE {
            let _ = SetStdHandle(STD_INPUT_HANDLE, stdin);
        }
    }
}

#[cfg(not(windows))]
fn attach_console() {}

/// Keep a panic readable when there is no console to print it to.
///
/// The message is appended to `%LOCALAPPDATA%\Planeweaver\panic.log`; the
/// default hook still runs so a panic launched with `--help` also reaches the
/// attached console. If the file cannot be created, the panic remains as
/// silent as the GUI subsystem makes it.
#[cfg(windows)]
fn install_panic_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = panic_log_path() {
            use std::io::Write as _;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                let message = if let Some(message) = info.payload().downcast_ref::<&str>() {
                    *message
                } else if let Some(message) = info.payload().downcast_ref::<String>() {
                    message.as_str()
                } else {
                    "non-string panic payload"
                };
                let location = info
                    .location()
                    .map(|location| format!("{}:{}", location.file(), location.line()))
                    .unwrap_or_else(|| "unknown location".to_string());
                let _ = writeln!(file, "planeweaver panic at {location}\n{message}\n");
            }
        }
        default_hook(info);
    }));
}

#[cfg(windows)]
fn panic_log_path() -> Option<std::path::PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| std::path::PathBuf::from(home).join("AppData").join("Local"))
        })?;
    let directory = local.join("Planeweaver");
    std::fs::create_dir_all(&directory).ok()?;
    Some(directory.join("panic.log"))
}

/// Whether the command line asks for the version, before any other flag is
/// interpreted. `--version` is a question like `--help`: it prints the
/// version Cargo compiled in and exits successfully.
fn version_requested(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--version" || arg == "-V")
}

fn main() {
    #[cfg(windows)]
    install_panic_log();
    mark_process_start();

    let raw: Vec<String> = std::env::args().skip(1).collect();
    let version = version_requested(&raw);
    let parsed = Args::parse(raw.into_iter());
    let invocation = match &parsed {
        _ if version => Invocation::Version,
        Ok(None) => Invocation::Help,
        Err(_) => Invocation::ParseError,
        Ok(Some(args)) => Invocation::Run {
            dump: args.dump.is_some(),
            list_displays: args.list_displays,
            capture: args.capture.is_some(),
            list_extensions: args.list_extensions.is_some(),
        },
    };
    if needs_console(invocation) {
        attach_console();
    }

    if version {
        println!("planeweaver {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let args = match parsed {
        Ok(Some(args)) => args,
        // `--help` is a question, not a mistake: it goes to stdout and
        // exits successfully, so a script can read it.
        Ok(None) => {
            println!("{USAGE}");
            return;
        }
        Err(error) => {
            eprintln!("planeweaver: {error}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };

    if let Err(error) = run(args) {
        // An ordinary launch is a GUI invocation, so it did not attach above.
        // A failure still deserves to be read by whoever started it from a
        // shell; when there is no parent console, this does nothing.
        attach_console();
        eprintln!("planeweaver: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{needs_console, version_requested, Invocation};

    #[test]
    fn help_version_and_parse_errors_need_a_console() {
        assert!(needs_console(Invocation::Help));
        assert!(needs_console(Invocation::Version));
        assert!(needs_console(Invocation::ParseError));
    }

    #[test]
    fn version_is_recognised_wherever_it_sits() {
        assert!(version_requested(&["--version".to_string()]));
        assert!(version_requested(&["-V".to_string()]));
        assert!(version_requested(&[
            "a-map.png".to_string(),
            "--version".to_string()
        ]));
        assert!(!version_requested(&["--help".to_string()]));
        assert!(!version_requested(&[]));
    }

    #[test]
    fn the_printing_commands_need_a_console() {
        assert!(needs_console(Invocation::Run {
            dump: true,
            list_displays: false,
            capture: false,
            list_extensions: false,
        }));
        assert!(needs_console(Invocation::Run {
            dump: false,
            list_displays: true,
            capture: false,
            list_extensions: false,
        }));
        assert!(needs_console(Invocation::Run {
            dump: false,
            list_displays: false,
            capture: true,
            list_extensions: false,
        }));
        assert!(needs_console(Invocation::Run {
            dump: false,
            list_displays: false,
            capture: false,
            list_extensions: true,
        }));
    }

    #[test]
    fn an_ordinary_gui_launch_does_not_need_a_console() {
        assert!(!needs_console(Invocation::Run {
            dump: false,
            list_displays: false,
            capture: false,
            list_extensions: false,
        }));
    }
}
