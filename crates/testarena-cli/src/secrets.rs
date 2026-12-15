//! Secrets in the OS keychain, with environment-variable overrides for CI.

use anyhow::{bail, Context, Result};
use testarena_core::secrets::is_valid_name;
use testarena_core::Secrets;

/// Keychain service name all Test-Arena secrets are stored under.
pub const SERVICE: &str = "test-arena";

/// Environment variable that overrides a keychain secret, e.g. on CI runners
/// that have no keychain: `TESTARENA_SECRET_<NAME>`.
pub fn env_var(name: &str) -> String {
    format!("TESTARENA_SECRET_{name}")
}

/// Where secret values live.
pub trait Store {
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> Result<()>;
    /// Returns false when there was nothing to delete.
    fn delete(&self, name: &str) -> Result<bool>;
}

/// The OS keychain: macOS Keychain, Windows Credential Manager or the
/// Secret Service (GNOME Keyring, KWallet) on Linux.
pub struct Keychain;

impl Keychain {
    fn entry(name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE, name).context("opening the OS keychain")
    }
}

impl Store for Keychain {
    fn get(&self, name: &str) -> Result<Option<String>> {
        match Self::entry(name)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e).with_context(|| {
                format!(
                    "reading secret {name} from the OS keychain (without a keychain, set {} instead)",
                    env_var(name)
                )
            }),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        Self::entry(name)?.set_password(value).with_context(|| {
            format!(
                "saving secret {name} to the OS keychain (without a keychain, set {} instead)",
                env_var(name)
            )
        })
    }

    fn delete(&self, name: &str) -> Result<bool> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(e) => {
                Err(e).with_context(|| format!("deleting secret {name} from the OS keychain"))
            }
        }
    }
}

pub fn check_name(name: &str) -> Result<()> {
    if !is_valid_name(name) {
        bail!(
            "secret name `{name}` must use only letters, digits and _, and not start with a digit"
        );
    }
    Ok(())
}

/// Load every named secret: the environment variable wins, then the store.
/// All missing names are reported at once.
pub fn load(
    names: &[String],
    env: impl Fn(&str) -> Option<String>,
    store: &dyn Store,
) -> Result<Secrets> {
    let mut values = Vec::new();
    let mut missing = Vec::new();
    for name in names {
        let value = match env(&env_var(name)).filter(|v| !v.is_empty()) {
            Some(v) => Some(v),
            None => store.get(name)?,
        };
        match value {
            Some(v) => values.push((name.clone(), v)),
            None => missing.push(name.as_str()),
        }
    }
    if !missing.is_empty() {
        let hints: Vec<String> = missing
            .iter()
            .map(|n| format!("  test-arena secret set {n}   (or set {})", env_var(n)))
            .collect();
        bail!(
            "the plan needs secret(s) that are not set: {}\n{}",
            missing.join(", "),
            hints.join("\n")
        );
    }
    Ok(Secrets::new(values))
}

/// Read a secret value: hidden prompt on a terminal, one line from a pipe.
pub fn read_value(name: &str) -> Result<String> {
    use std::io::IsTerminal;
    let value = if std::io::stdin().is_terminal() {
        rpassword::prompt_password(format!("Value for {name}: "))?
    } else {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        line.trim_end_matches(['\r', '\n']).to_string()
    };
    if value.is_empty() {
        bail!("empty value; nothing saved");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryStore(Mutex<HashMap<String, String>>);

    impl Store for MemoryStore {
        fn get(&self, name: &str) -> Result<Option<String>> {
            Ok(self.0.lock().unwrap().get(name).cloned())
        }
        fn set(&self, name: &str, value: &str) -> Result<()> {
            self.0.lock().unwrap().insert(name.into(), value.into());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<bool> {
            Ok(self.0.lock().unwrap().remove(name).is_some())
        }
    }

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn env_overrides_store() {
        let store = MemoryStore::default();
        store.set("USER", "from-keychain").unwrap();
        store.set("PASS", "keychain-pass").unwrap();
        let env = |k: &str| (k == "TESTARENA_SECRET_USER").then(|| "from-env".to_string());
        let s = load(&names(&["USER", "PASS"]), env, &store).unwrap();
        assert_eq!(
            s.fill("{{USER}} {{PASS}}").unwrap(),
            "from-env keychain-pass"
        );
    }

    #[test]
    fn reports_every_missing_secret() {
        let store = MemoryStore::default();
        store.set("A", "x").unwrap();
        let err = load(&names(&["A", "B", "C"]), |_| None, &store)
            .unwrap_err()
            .to_string();
        assert!(err.contains("B, C"), "{err}");
        assert!(err.contains("test-arena secret set B"), "{err}");
        assert!(err.contains("TESTARENA_SECRET_C"), "{err}");
    }

    #[test]
    fn delete_reports_whether_anything_was_there() {
        let store = MemoryStore::default();
        store.set("A", "x").unwrap();
        assert!(store.delete("A").unwrap());
        assert!(!store.delete("A").unwrap());
    }

    #[test]
    fn names_are_checked() {
        assert!(check_name("TEST_PASSWORD").is_ok());
        assert!(check_name("bad-name").is_err());
    }
}
