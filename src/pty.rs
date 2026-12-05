//! ConPTY session management.

use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

/// Injected into PowerShell so each prompt reports the current directory via OSC 7.
const PROMPT_HOOK: &str = r#"$global:__lumen_prompt = $function:prompt; function global:prompt { try { $p = (Get-Location).ProviderPath; if ($p) { [Console]::Write("$([char]27)]7;file://$env:COMPUTERNAME/$($p -replace '\\','/')$([char]7)") } } catch {}; if ($global:__lumen_prompt) { & $global:__lumen_prompt } else { "PS $($executionContext.SessionState.Path.CurrentLocation)> " } }"#;

pub struct Session {
    pub master: Box<dyn MasterPty + Send>,
    pub writer: Box<dyn Write + Send>,
    pub rx: Receiver<Vec<u8>>,
    child: Box<dyn Child + Send + Sync>,
    cols: u16,
    rows: u16,
}

impl Session {
    pub fn spawn(
        cols: u16,
        rows: u16,
        no_profile: bool,
        initial: Option<String>,
        shell_override: Option<String>,
        shell_args: &[String],
        cwd: Option<String>,
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(to_io)?;

        let shell = shell_override.unwrap_or_else(pick_shell);
        let mut cmd = CommandBuilder::new(&shell);
        if shell.ends_with("pwsh.exe") || shell.ends_with("powershell.exe") {
            cmd.arg("-NoLogo");
            if no_profile {
                cmd.arg("-NoProfile");
            }
            // ConPTY does not always report VT support, which makes PowerShell 7
            // downgrade Write-Host colours to plain text. Force ANSI output so
            // colours reach Lumen, and run any initial command after it.
            let mut init = String::from(
                "if ($PSVersionTable.PSVersion.Major -ge 7) { $PSStyle.OutputRendering='Ansi' }; ",
            );
            if std::env::var_os("LUMEN_NO_HOOK").is_none() {
                init.push_str(PROMPT_HOOK);
                if std::env::var_os("LUMEN_NO_HISTORY").is_some() {
                    init.push_str(
                        "; try { Import-Module PSReadLine -ErrorAction Stop; \
                     Set-PSReadLineOption -HistorySaveStyle SaveNothing } catch {}",
                    );
                }
            }
            if let Some(script) = initial {
                init.push_str("; ");
                init.push_str(&script);
            }
            cmd.arg("-NoExit");
            cmd.arg("-Command");
            cmd.arg(init);
        } else {
            for arg in shell_args {
                cmd.arg(arg);
            }
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "Lumen");
        let is_wsl = shell.to_ascii_lowercase().ends_with("wsl.exe");
        if !is_wsl {
            if let Some(dir) = cwd {
                cmd.cwd(dir);
            } else if let Some(home) = std::env::var_os("USERPROFILE") {
                cmd.cwd(home);
            }
        }

        let child = pair.slave.spawn_command(cmd).map_err(to_io)?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().map_err(to_io)?;
        let writer = pair.master.take_writer().map_err(to_io)?;

        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("lumen-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            let _ = tx.send(Vec::new());
                            break;
                        }
                        Ok(n) => {
                            if tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                            wake();
                        }
                        Err(_) => break,
                    }
                }
            })
            .ok();

        Ok(Self {
            master: pair.master,
            writer,
            rx,
            child,
            cols,
            rows,
        })
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
    }

    /// Non-blocking check for the child process having exited.
    pub fn exited_now(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    pub fn write(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    /// Non-blocking drain of pending output.
    pub fn try_read(&self) -> Option<Vec<u8>> {
        match self.rx.try_recv() {
            Ok(chunk) => Some(chunk),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => None,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn to_io(err: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(err.to_string())
}

fn pick_shell() -> String {
    if let Ok(path) = which("pwsh.exe") {
        return path;
    }
    if let Ok(comspec) = std::env::var("COMSPEC") {
        return comspec;
    }
    "powershell.exe".to_string()
}

fn which(exe: &str) -> Result<String, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Ok(candidate.to_string_lossy().into_owned());
        }
    }
    Err(())
}
