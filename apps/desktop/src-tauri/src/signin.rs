//! Claude sign-in through Anthropic's `ant` CLI: the user approves in the
//! browser, the CLI keeps the credential, and Paperbat never stores it.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const LOGIN_WAIT: Duration = Duration::from_secs(300);
const NOT_INSTALLED: &str = "The Anthropic CLI (ant) is not installed or not on PATH. See \
    https://platform.claude.com/docs/en/manage-claude/authentication";

fn ant(args: &[&str]) -> Command {
    let mut command = Command::new("ant");
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// A short-lived token for the signed-in account.
pub(super) fn access_token() -> Result<String, String> {
    let output = ant(&["auth", "print-credentials", "--access-token"])
        .output()
        .map_err(|_| NOT_INSTALLED.to_string())?;
    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || token.is_empty() || token.contains(char::is_whitespace) {
        return Err(
            "Not signed in to Claude: use \"Login Claude\" or enter an API key".to_string(),
        );
    }
    Ok(token)
}

/// Open the browser sign-in and wait for the user to finish it.
fn login() -> Result<(), String> {
    let mut child = ant(&["auth", "login"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| NOT_INSTALLED.to_string())?;
    let started = Instant::now();
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => {
                return Err("Sign-in failed. Run `ant auth login` in a terminal to see why".into());
            }
            None if started.elapsed() > LOGIN_WAIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Sign-in was not finished within 5 minutes".to_string());
            }
            None => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn logout() -> Result<(), String> {
    let status = ant(&["auth", "logout"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| NOT_INSTALLED.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Logout failed. Run `ant auth logout` in a terminal to see why".to_string())
    }
}

#[tauri::command]
pub async fn cmd_auth_status(service: String) -> Result<bool, String> {
    super::chat::blocking(move || {
        Ok(match service.as_str() {
            "claude" => access_token().is_ok(),
            "codex" => super::codex::signed_in().is_ok(),
            _ => false,
        })
    })
    .await
}

#[tauri::command]
pub async fn cmd_auth_logout(service: String) -> Result<(), String> {
    super::chat::blocking(move || match service.as_str() {
        "claude" => logout(),
        "codex" => super::codex::logout(),
        _ => Err("Unknown service".to_string()),
    })
    .await
}

#[tauri::command]
pub async fn cmd_claude_login() -> Result<(), String> {
    super::chat::blocking(login).await
}
