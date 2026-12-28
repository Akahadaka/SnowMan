//! The mod.io sign-in and API key, kept in Windows Credential Manager.

use crate::error::Result;
use crate::modio::Credentials;

#[derive(Clone, Copy)]
pub enum Secret {
    Token,
    ApiKey,
}

impl Secret {
    #[cfg(windows)]
    fn name(self) -> &'static str {
        match self {
            Self::Token => "modio-token",
            Self::ApiKey => "modio-api-key",
        }
    }
}

#[cfg(windows)]
fn entry(service: &str, secret: Secret) -> Result<keyring::Entry> {
    use crate::error::Context;
    keyring::Entry::new(service, secret.name()).context(|| "Cannot open Windows Credential Manager")
}

#[cfg(windows)]
pub fn save(service: &str, secret: Secret, value: Option<&str>) -> Result<()> {
    use crate::error::Context;
    let entry = entry(service, secret)?;
    match value {
        // Stored as bytes: as text it would take double the space, and Windows allows only 2.5 KB.
        Some(value) => entry.set_secret(value.as_bytes()),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            other => other,
        },
    }
    .context(|| "Windows Credential Manager refused the change")
}

#[cfg(windows)]
pub fn load(service: &str) -> Credentials {
    let read = |secret| {
        let bytes = entry(service, secret).ok()?.get_secret().ok()?;
        String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
    };
    Credentials {
        token: read(Secret::Token),
        api_key: read(Secret::ApiKey),
    }
}

#[cfg(not(windows))]
pub fn save(_service: &str, _secret: Secret, _value: Option<&str>) -> Result<()> {
    Err("Signing in is only supported on Windows.".into())
}

#[cfg(not(windows))]
pub fn load(_service: &str) -> Credentials {
    Credentials::default()
}
