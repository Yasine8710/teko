//! Tauri commands called from the UI.

use crate::log;
use teko_win::keys;

pub const PROVIDERS: [&str; 4] = ["gemini", "anthropic", "openai", "ollama"];

fn known(provider: &str) -> Result<(), String> {
    if PROVIDERS.contains(&provider) {
        Ok(())
    } else {
        Err(format!("unknown provider {provider}"))
    }
}

fn plain(e: keys::KeyError) -> String {
    match e {
        keys::KeyError::Invalid => "That key looks empty or too long.".into(),
        keys::KeyError::Os(m) => {
            log(&format!("credential manager: {m}"));
            "Windows could not save the key.".into()
        }
    }
}

/// Saves the key in Credential Manager. The key never comes back to the UI.
#[tauri::command]
pub fn set_key(provider: String, key: String) -> Result<(), String> {
    known(&provider)?;
    keys::set(keys::SERVICE, &provider, &key).map_err(plain)
}

#[tauri::command]
pub fn has_key(provider: String) -> Result<bool, String> {
    known(&provider)?;
    keys::get(keys::SERVICE, &provider)
        .map(|k| k.is_some())
        .map_err(plain)
}

#[tauri::command]
pub fn delete_key(provider: String) -> Result<(), String> {
    known(&provider)?;
    keys::delete(keys::SERVICE, &provider).map_err(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_provider_is_refused_before_credential_manager() {
        assert!(set_key("evil/../x".into(), "k".into()).is_err());
        assert!(has_key("".into()).is_err());
        assert!(delete_key("Gemini".into()).is_err());
    }
}
