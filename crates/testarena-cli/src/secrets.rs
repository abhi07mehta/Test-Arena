//! Reading secret values from the terminal. Storage lives in
//! `testarena_core::keychain`.

use anyhow::{bail, Result};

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
