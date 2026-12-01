//! Starting programs without a console window on Windows.
//!
//! A windowed app that starts a console program (ffmpeg, curl, PowerShell, `reg`, `where`, the Arcade helper, a
//! version check) gets a new console window for it unless it asks for none: a window flashes up for every start, and
//! one stays for as long as the program runs, so a busy app filled the screen with them. Every program an Arcade app
//! starts goes through [`command`] (or [`hide_console`] for a `Command` made elsewhere); `clippy.toml` rejects
//! `Command::new` so a new call can't bring the windows back. Elsewhere this changes nothing.

use std::ffi::OsStr;
use std::process::Command;

/// `CREATE_NO_WINDOW`: a console program gets no console window. A windowed program is unaffected.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `Command::new(program)` that never opens a console window on Windows.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(clippy::disallowed_methods)] // the one place that may
    let mut cmd = Command::new(program);
    hide_console(&mut cmd);
    cmd
}

/// Makes `cmd` start without a console window on Windows. It sets the creation flags, so call it before any
/// other `creation_flags` (those replace it, as a detached start that needs no console does).
pub fn hide_console(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_command_runs_and_its_output_comes_back() {
        let mut cmd = if cfg!(windows) {
            let mut cmd = super::command("cmd");
            cmd.args(["/C", "echo arcade"]);
            cmd
        } else {
            let mut cmd = super::command("sh");
            cmd.args(["-c", "echo arcade"]);
            cmd
        };
        let output = cmd.output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("arcade"));
    }
}
