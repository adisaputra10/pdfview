//! API keys the user chose to keep, in Windows Credential Manager. A key is
//! filed under one server address and is only ever sent to that address. The
//! webview can save or delete a key but never read it back.

use super::providers::api_base;

#[cfg(windows)]
mod store {
    use keyring::{Entry, Error};

    const SERVICE: &str = "paperbat-ai";

    fn entry(address: &str) -> Result<Entry, String> {
        Entry::new(SERVICE, address).map_err(|e| e.to_string())
    }

    pub fn save(address: &str, key: &str) -> Result<(), String> {
        entry(address)?.set_password(key).map_err(|e| e.to_string())
    }

    pub fn load(address: &str) -> Option<String> {
        entry(address).ok()?.get_password().ok()
    }

    pub fn delete(address: &str) -> Result<(), String> {
        match entry(address)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(not(windows))]
mod store {
    const UNSUPPORTED: &str = "Saving API keys is only supported on Windows";

    pub fn save(_: &str, _: &str) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    pub fn load(_: &str) -> Option<String> {
        None
    }

    pub fn delete(_: &str) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }
}

/// The key to use: the one typed now, else the one saved for this address.
pub(super) fn resolve(base: &str, typed: &str) -> String {
    let typed = typed.trim();
    if typed.is_empty() {
        store::load(base).unwrap_or_default()
    } else {
        typed.to_string()
    }
}

#[tauri::command]
pub async fn cmd_key_save(base_url: String, api_key: String) -> Result<(), String> {
    super::chat::blocking(move || {
        let (address, key) = (api_base(&base_url), api_key.trim());
        if address.is_empty() || key.is_empty() {
            return Err("Enter the server address and the API key first".to_string());
        }
        store::save(&address, key)
    })
    .await
}

#[tauri::command]
pub async fn cmd_key_delete(base_url: String) -> Result<(), String> {
    super::chat::blocking(move || store::delete(&api_base(&base_url))).await
}

#[tauri::command]
pub async fn cmd_key_saved(base_url: String) -> Result<bool, String> {
    super::chat::blocking(move || Ok(store::load(&api_base(&base_url)).is_some())).await
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_saved_key_is_used_only_for_its_own_address() {
        let address = format!("https://paperbat-test-{}.invalid/v1", std::process::id());
        store::save(&address, "dummy").unwrap();
        assert_eq!(resolve(&address, " "), "dummy");
        assert_eq!(resolve(&address, "typed"), "typed");
        assert_eq!(resolve("https://other.invalid/v1", ""), "");
        store::delete(&address).unwrap();
        assert_eq!(resolve(&address, ""), "");
    }
}
