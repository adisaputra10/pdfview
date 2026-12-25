//! File handling for post-quantum protection; the cryptography is in pdf-core.

use pdf_core::pqc::{self, Recipient};
use std::path::Path;

/// Key files are small; refuse anything else before reading it.
const MAX_KEY_FILE: u64 = 64 * 1024;

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("Could not read {path}: {e}"))
}

fn read_key(path: &str) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_KEY_FILE {
        return Err("This is not a Paperbat key file".to_string());
    }
    String::from_utf8(read(path)?).map_err(|_| "This is not a Paperbat key file".to_string())
}

fn same_file(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Write through a temporary file, and never over one of the files read.
fn write(output: &str, bytes: &[u8], inputs: &[&str]) -> Result<(), String> {
    if inputs.iter().any(|input| same_file(input, output)) {
        return Err("Choose a different file name for the result".to_string());
    }
    let tmp = Path::new(output).with_extension("paperbat-tmp");
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, output))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("Could not save {output}: {e}")
        })
}

#[tauri::command]
pub async fn cmd_pqc_new_key(
    name: String,
    password: String,
    public_path: String,
    private_path: String,
) -> Result<String, String> {
    super::chat::blocking(move || {
        if public_path == private_path {
            return Err("The two key files need different names".to_string());
        }
        let identity = pqc::generate_identity(&name, &password)?;
        write(&private_path, identity.private.as_bytes(), &[])?;
        write(&public_path, identity.public.as_bytes(), &[&private_path])?;
        Ok(identity.fingerprint)
    })
    .await
}

#[tauri::command]
pub async fn cmd_pqc_key_info(path: String) -> Result<Recipient, String> {
    super::chat::blocking(move || pqc::recipient(&read_key(&path)?)).await
}

#[tauri::command]
pub async fn cmd_pqc_seal(
    input: String,
    public_path: String,
    output: String,
) -> Result<(), String> {
    super::chat::blocking(move || {
        let sealed = pqc::seal(&read(&input)?, &read_key(&public_path)?)?;
        write(&output, &sealed, &[&input, &public_path])
    })
    .await
}

#[tauri::command]
pub async fn cmd_pqc_open(
    input: String,
    private_path: String,
    password: String,
    output: String,
) -> Result<(), String> {
    super::chat::blocking(move || {
        let plain = pqc::open(&read(&input)?, &read_key(&private_path)?, &password)?;
        write(&output, &plain, &[&input, &private_path])
    })
    .await
}
