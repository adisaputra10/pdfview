//! ChatGPT sign-in through OpenAI's Codex program, installed by the user. Codex
//! keeps the credential; Paperbat passes it text and reads back the reply.
//!
//! Codex is an agent, so every tool is switched off and it runs in an empty
//! folder: the model must only see the text it is given.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Stands in for a server address in the chat settings.
pub(super) const ADDRESS: &str = "codex://cli";

const LOGIN_WAIT: Duration = Duration::from_secs(300);
const REPLY_WAIT: Duration = Duration::from_secs(600);
const NOT_INSTALLED: &str = "Codex is not installed. Install the Codex CLI or the OpenAI extension \
    for VS Code";
const DISABLED_FEATURES: [&str; 13] = [
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "remote_plugin",
    "hooks",
    "browser_use",
    "browser_use_external",
    "in_app_browser",
    "computer_use",
    "image_generation",
    "view_image",
    "multi_agent",
];

/// `codex` on PATH, else the newest copy bundled with the VS Code extension.
fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "codex.exe" } else { "codex" };
    if let Some(found) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|p| p.is_absolute() && p.is_file())
    }) {
        return Some(found);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    let extensions = PathBuf::from(home).join(".vscode").join("extensions");
    std::fs::read_dir(extensions)
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("openai.chatgpt-")
        })
        .filter_map(|e| {
            let found = std::fs::read_dir(e.path().join("bin"))
                .ok()?
                .flatten()
                .map(|d| d.path().join(name))
                .find(|p| p.is_file())?;
            Some((version_of(&e.file_name().to_string_lossy()), found))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

fn version_of(folder: &str) -> Vec<u32> {
    folder
        .trim_start_matches("openai.chatgpt-")
        .split(['.', '-'])
        .map_while(|part| part.parse().ok())
        .collect()
}

fn codex() -> Result<Command, String> {
    let mut command = Command::new(program().ok_or(NOT_INSTALLED)?);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

fn wait(mut child: Child, limit: Duration) -> Result<bool, String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status.success());
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Codex did not finish in time".to_string());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub(super) fn signed_in() -> Result<(), String> {
    let child = codex()?
        .args(["login", "status"])
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if wait(child, Duration::from_secs(20))? {
        Ok(())
    } else {
        Err("Not signed in to Codex: use \"Login Codex\"".to_string())
    }
}

pub(super) fn logout() -> Result<(), String> {
    let child = codex()?
        .arg("logout")
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if wait(child, Duration::from_secs(60))? {
        Ok(())
    } else {
        Err("Logout failed. Run `codex logout` in a terminal to see why".to_string())
    }
}

/// Open the browser sign-in and wait for the user to finish it.
fn login() -> Result<(), String> {
    if signed_in().is_ok() {
        return Ok(());
    }
    let child = codex()?
        .arg("login")
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if wait(child, LOGIN_WAIT)? {
        Ok(())
    } else {
        Err("Sign-in failed. Run `codex login` in a terminal to see why".to_string())
    }
}

/// Codex takes one prompt, so the conversation is written out as text.
fn transcript(messages: &[Value]) -> String {
    let mut prompt = String::new();
    for message in messages {
        let label = match message["role"].as_str() {
            Some("system") => "Instructions",
            Some("assistant") => "Earlier answer",
            _ => "User",
        };
        let content = message["content"].as_str().unwrap_or_default();
        prompt.push_str(&format!("## {label}\n{content}\n\n"));
    }
    prompt.push_str("Reply to the last user message with text only. Do not use any tool.\n");
    prompt
}

pub(super) fn complete(model: &str, messages: &[Value]) -> Result<String, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = super::session_temp_dir().join("codex");
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let empty = base.join("empty");
    std::fs::create_dir_all(&empty).map_err(|e| e.to_string())?;
    let input = base.join(format!("prompt-{number}.txt"));
    let output = base.join(format!("reply-{number}.txt"));
    let errors = base.join(format!("errors-{number}.txt"));
    std::fs::write(&input, transcript(messages)).map_err(|e| e.to_string())?;

    let mut command = codex()?;
    command.args([
        "exec",
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-user-config",
        "--ignore-rules",
        "--no-read-memories",
        "--no-subagents",
        "--sandbox",
        "read-only",
        "--web-search",
        "disabled",
        "--color",
        "never",
    ]);
    for feature in DISABLED_FEATURES {
        command.args(["--disable", feature]);
    }
    if !model.is_empty() {
        command.args(["--model", model]);
    }
    command
        .arg("--cd")
        .arg(&empty)
        .arg("--output-last-message")
        .arg(&output)
        .arg("-")
        .stdin(std::fs::File::open(&input).map_err(|e| e.to_string())?)
        .stderr(std::fs::File::create(&errors).map_err(|e| e.to_string())?);
    let succeeded = command
        .spawn()
        .map_err(|e| e.to_string())
        .and_then(|child| wait(child, REPLY_WAIT));

    let reply = std::fs::read_to_string(&output).unwrap_or_default();
    let log = std::fs::read_to_string(&errors).unwrap_or_default();
    // The prompt holds document text: do not keep it longer than needed.
    for path in [&input, &output, &errors] {
        let _ = std::fs::remove_file(path);
    }
    if succeeded? && !reply.trim().is_empty() {
        return Ok(reply.trim().to_string());
    }
    let detail = log
        .lines()
        .rev()
        .find(|line| line.contains("ERROR"))
        .or_else(|| log.lines().rev().find(|line| !line.trim().is_empty()))
        .unwrap_or("no reply");
    Err(format!(
        "Codex failed: {}",
        detail.chars().take(300).collect::<String>()
    ))
}

#[tauri::command]
pub async fn cmd_codex_login() -> Result<(), String> {
    super::chat::blocking(login).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_extension_folders_sort_higher() {
        assert!(
            version_of("openai.chatgpt-26.100.1-win32-x64")
                > version_of("openai.chatgpt-26.99.5-win32-x64")
        );
    }
}
