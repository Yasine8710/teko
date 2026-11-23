//! API keys in Windows Credential Manager (generic credentials, per user). Never in settings.json.
//! Target name: `<service>/<provider>`, e.g. `Teko/gemini`.
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS,
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

/// The service name the app uses. Tests pass their own so they never touch real keys.
pub const SERVICE: &str = "Teko";
/// CRED_MAX_CREDENTIAL_BLOB_SIZE (5 * 512 bytes).
const MAX_BLOB: usize = 5 * 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// Empty after trimming, or longer than Credential Manager allows.
    Invalid,
    Os(String),
}

fn target(service: &str, provider: &str) -> HSTRING {
    HSTRING::from(format!("{service}/{provider}"))
}

/// Stores `key` (trimmed) for `provider`, replacing any old one.
pub fn set(service: &str, provider: &str, key: &str) -> Result<(), KeyError> {
    let key = key.trim();
    if key.is_empty() || key.len() > MAX_BLOB {
        return Err(KeyError::Invalid);
    }
    let name = target(service, provider);
    let mut blob = key.as_bytes().to_vec();
    let cred = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_ptr() as *mut _),
        Comment: PWSTR::null(),
        LastWritten: FILETIME::default(),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: PWSTR::null(),
        UserName: PWSTR::null(),
    };
    unsafe { CredWriteW(&cred, 0) }.map_err(|e| KeyError::Os(e.message()))
}

/// The stored key, or None when there is none.
pub fn get(service: &str, provider: &str) -> Result<Option<String>, KeyError> {
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    match unsafe { CredReadW(&target(service, provider), CRED_TYPE_GENERIC, None, &mut p) } {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
        Err(e) => return Err(KeyError::Os(e.message())),
    }
    let key = unsafe {
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let s = String::from_utf8_lossy(bytes).into_owned();
        CredFree(p as *const _);
        s
    };
    Ok(Some(key))
}

/// Removes the key. Deleting a key that does not exist is fine.
pub fn delete(service: &str, provider: &str) -> Result<(), KeyError> {
    match unsafe { CredDeleteW(&target(service, provider), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() != ERROR_NOT_FOUND.to_hresult() => Err(KeyError::Os(e.message())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A per-run service name: parallel test runs and the real `Teko` entries never collide.
    fn service() -> String {
        format!("TekoTest-{}", std::process::id())
    }

    #[test]
    fn set_get_delete_round_trip() {
        let s = service();
        assert_eq!(get(&s, "gemini"), Ok(None));
        set(&s, "gemini", "  AIza-secret\n").unwrap();
        assert_eq!(get(&s, "gemini"), Ok(Some("AIza-secret".into())));
        set(&s, "gemini", "second").unwrap();
        assert_eq!(get(&s, "gemini"), Ok(Some("second".into())));
        delete(&s, "gemini").unwrap();
        assert_eq!(get(&s, "gemini"), Ok(None));
        delete(&s, "gemini").unwrap(); // idempotent
    }

    #[test]
    fn providers_are_separate() {
        let s = format!("{}-p", service());
        set(&s, "openai", "sk-1").unwrap();
        assert_eq!(get(&s, "anthropic"), Ok(None));
        assert_eq!(get(&s, "openai"), Ok(Some("sk-1".into())));
        delete(&s, "openai").unwrap();
    }

    #[test]
    fn empty_or_oversized_key_is_rejected() {
        let s = format!("{}-e", service());
        assert_eq!(set(&s, "gemini", "   "), Err(KeyError::Invalid));
        assert_eq!(
            set(&s, "gemini", &"x".repeat(MAX_BLOB + 1)),
            Err(KeyError::Invalid)
        );
        assert_eq!(get(&s, "gemini"), Ok(None));
    }
}
