//! The few things that differ between Windows, macOS and Linux.
//!
//! `cmd`, `taskkill`, `explorer` and `powershell` used to be written out at
//! every call site, so the macOS and Linux downloads could not run a script,
//! stop one or open a folder. Everything platform-specific lives here now.

use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Keep a console from flashing up behind the app.
pub fn hide_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// A command line, run the way typing it into a terminal would run it.
pub fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        // The line is passed through untouched. Handing it over as an ordinary
        // argument escapes its quotes with backslashes, which cmd does not
        // understand, so `node -e "..."` arrived broken.
        cmd.raw_arg(format!("/D /S /C \"{line}\""));
        hide_window(&mut cmd);
        cmd
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt as _;
        let mut cmd = Command::new("sh");
        cmd.args(["-c", line]);
        // Its own group, so stopping it also stops whatever it started.
        cmd.process_group(0);
        cmd
    }
}

/// End a process and everything it started.
pub fn kill_tree(pid: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let out = hide_window(&mut Command::new(format!(r"{root}\System32\taskkill.exe")))
            .args(["/PID", &pid.to_string(), "/F", "/T"])
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&out.stderr).to_string();
        if text.to_lowercase().contains("denied") {
            return Err("Windows did not allow it. That program runs with higher rights than DevDeck.".into());
        }
        // Already gone counts as stopped.
        if out.status.code() == Some(128) {
            return Ok(());
        }
        Err(text.trim().to_string())
    }
    #[cfg(not(windows))]
    {
        let signal = |sig: &str, target: &str| {
            Command::new("kill").args([sig, "--", target]).status().map(|s| s.success()).unwrap_or(false)
        };
        let group = format!("-{pid}");
        let one = pid.to_string();
        if !signal("-TERM", &group) && !signal("-TERM", &one) {
            return Ok(());
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if !signal("-0", &one) {
                return Ok(());
            }
        }
        if signal("-KILL", &group) || signal("-KILL", &one) {
            Ok(())
        } else {
            Err("It did not stop. It may belong to another user.".into())
        }
    }
}

/// Open a folder or file with whatever the system uses for it.
pub fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(path).spawn().map(|_| ()).map_err(|e| format!("Could not open it: {e}"))
}

/// Open a terminal in `dir`, optionally with a program already running in it.
pub fn open_terminal(dir: &Path, program: Option<&str>) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        // The folder is set directly instead of through `cd`, so a path with
        // an `&` or a `%` in it cannot be read as part of a command.
        cmd.current_dir(dir).creation_flags(CREATE_NEW_CONSOLE);
        if let Some(p) = program {
            cmd.raw_arg(format!("/K {p}"));
        }
        cmd.spawn().map(|_| ()).map_err(|e| format!("Could not open a terminal: {e}"))
    }
    #[cfg(target_os = "macos")]
    {
        let Some(p) = program else {
            return Command::new("open").args(["-a", "Terminal"]).arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string());
        };
        let folder = dir.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "tell application \"Terminal\"\nactivate\ndo script \"cd \" & quoted form of \"{folder}\" & \" && {p}\"\nend tell"
        );
        Command::new("osascript").args(["-e", &script]).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for term in ["x-terminal-emulator", "gnome-terminal", "konsole", "kitty", "alacritty", "xterm"] {
            let mut cmd = Command::new(term);
            cmd.current_dir(dir);
            if let Some(p) = program {
                cmd.args([if term == "gnome-terminal" { "--" } else { "-e" }, "sh", "-c", p]);
            }
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        Err("No terminal program was found".into())
    }
}

/// What this computer is called, for the list on the phone.
pub fn hostname() -> String {
    sysinfo::System::host_name()
        .ok()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "This computer".to_string())
}

/// Holds a script's whole process tree.
///
/// On Windows this is a job object. Closing it ends everything in it, however
/// many layers down, and Windows closes it for us if DevDeck itself dies, so a
/// crash cannot leave a server behind on port 3000.
pub struct Tree {
    #[cfg(windows)]
    job: Option<win32job::Job>,
    pid: u32,
}

impl Tree {
    pub fn adopt(child: &std::process::Child) -> Self {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            let mut limits = win32job::ExtendedLimitInfo::new();
            limits.limit_kill_on_job_close();
            let job = win32job::Job::create_with_limit_info(&limits)
                .ok()
                .filter(|j| j.assign_process(child.as_raw_handle() as isize).is_ok());
            Tree { job, pid: child.id() }
        }
        #[cfg(not(windows))]
        Tree { pid: child.id() }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Stop everything in the tree.
    pub fn kill(self) {
        #[cfg(windows)]
        if let Some(job) = self.job {
            drop(job);
            return;
        }
        let _ = kill_tree(self.pid);
    }

    /// The script ended by itself: let go without ending helpers it left
    /// running on purpose, such as the Gradle daemon or the adb server.
    pub fn release(self) {
        #[cfg(windows)]
        if let Some(job) = self.job {
            let _ = job.set_extended_limit_info(&win32job::ExtendedLimitInfo::new());
        }
    }
}

/// Give the app the PATH a terminal would have.
///
/// An app opened from the macOS Dock or a Linux launcher gets a bare PATH
/// without Homebrew or nvm, so `node` looks uninstalled. The login shell knows.
#[cfg(not(windows))]
pub fn adopt_login_path() {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let Ok(out) = Command::new(shell).args(["-ilc", "printf '\\n__PATH__%s' \"$PATH\""]).output() else { return };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if let Some(path) = text.rsplit("__PATH__").next().filter(|p| p.contains('/')) {
        let current = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}:{current}", path.trim()));
    }
}

#[cfg(windows)]
pub fn adopt_login_path() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_command_survives_the_shell() {
        let line = if cfg!(windows) { r#"echo "a b" & echo done"# } else { r#"echo "a b"; echo done"# };
        let out = shell(line).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(text.contains("a b"), "{text}");
        assert!(text.contains("done"), "{text}");
        assert!(!text.contains('\\'), "quotes were escaped: {text}");
    }

    #[test]
    fn the_exit_code_comes_through() {
        assert_eq!(shell("exit 3").status().unwrap().code(), Some(3));
    }
}
