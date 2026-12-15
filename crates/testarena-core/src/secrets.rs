//! Secret values for a run: `{{NAME}}` placeholders in actions are filled just
//! before they reach the browser, and values are masked back to placeholders in
//! everything the model, logs and reports see.

use testarena_ai::Action;

/// Values shorter than this are not masked: masking `a` would mangle every
/// word that contains the letter. Real secrets are longer.
pub const MIN_MASK_LEN: usize = 4;

/// Secret values loaded for one run, by name.
#[derive(Clone, Default)]
pub struct Secrets {
    /// `(name, value)`, longest value first so overlapping values mask cleanly.
    values: Vec<(String, String)>,
}

// Never print values, not even in debug output.
impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.values.iter().map(|(n, _)| n))
            .finish()
    }
}

/// Whether `name` is a valid secret name: letters, digits and `_`, not
/// starting with a digit.
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Secrets {
    pub fn new(values: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut values: Vec<_> = values.into_iter().collect();
        values.sort_by_key(|v| std::cmp::Reverse(v.1.len()));
        Self { values }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(|(n, _)| n.as_str())
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Replace `{{NAME}}` placeholders with their values. A placeholder whose
    /// name is not a loaded secret is an error (the model may have invented
    /// it); `{{` not followed by a valid name and `}}` is left as text.
    pub fn fill(&self, text: &str) -> Result<String, String> {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            match after.find("}}") {
                Some(end) if is_valid_name(after[..end].trim()) => {
                    let name = after[..end].trim();
                    let value = self.value(name).ok_or_else(|| {
                        let known: Vec<_> = self.names().collect();
                        format!(
                            "unknown secret {{{{{name}}}}}; this plan has: {}",
                            if known.is_empty() {
                                "none".to_string()
                            } else {
                                known.join(", ")
                            }
                        )
                    })?;
                    out.push_str(value);
                    rest = &after[end + 2..];
                }
                _ => {
                    out.push_str("{{");
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        Ok(out)
    }

    /// Fill placeholders in the parts of an action that reach the page.
    pub fn fill_action(&self, action: &Action) -> Result<Action, String> {
        Ok(match action {
            Action::Fill { element, value } => Action::Fill {
                element: element.clone(),
                value: self.fill(value)?,
            },
            Action::Navigate { url } => Action::Navigate {
                url: self.fill(url)?,
            },
            other => other.clone(),
        })
    }

    /// Replace every secret value in `text` with its `{{NAME}}` placeholder.
    pub fn mask(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (name, value) in &self.values {
            if value.chars().count() >= MIN_MASK_LEN && out.contains(value.as_str()) {
                out = out.replace(value.as_str(), &format!("{{{{{name}}}}}"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> Secrets {
        Secrets::new([
            ("USER".to_string(), "ada@example.com".to_string()),
            ("PASS".to_string(), "hunter22".to_string()),
            ("PIN".to_string(), "42".to_string()),
        ])
    }

    #[test]
    fn fills_placeholders() {
        let s = secrets();
        assert_eq!(
            s.fill("{{USER}} / {{ PASS }}").unwrap(),
            "ada@example.com / hunter22"
        );
        assert_eq!(s.fill("no placeholders").unwrap(), "no placeholders");
        assert_eq!(s.fill("{{not a name}} {{").unwrap(), "{{not a name}} {{");
    }

    #[test]
    fn unknown_placeholder_is_an_error() {
        let err = secrets().fill("{{TOKEN}}").unwrap_err();
        assert!(err.contains("unknown secret {{TOKEN}}"), "{err}");
        assert!(err.contains("PASS"), "{err}");
        assert!(Secrets::default()
            .fill("{{X}}")
            .unwrap_err()
            .contains("none"));
    }

    #[test]
    fn fills_only_fill_and_navigate_actions() {
        let s = secrets();
        let a = s
            .fill_action(&Action::Fill {
                element: "e1".into(),
                value: "{{PASS}}".into(),
            })
            .unwrap();
        assert_eq!(
            a,
            Action::Fill {
                element: "e1".into(),
                value: "hunter22".into()
            }
        );
        let a = s
            .fill_action(&Action::Navigate {
                url: "http://x/?u={{USER}}".into(),
            })
            .unwrap();
        assert_eq!(
            a,
            Action::Navigate {
                url: "http://x/?u=ada@example.com".into()
            }
        );
        let click = Action::Click {
            element: "{{PASS}}".into(),
        };
        assert_eq!(s.fill_action(&click).unwrap(), click);
    }

    #[test]
    fn masks_values_but_not_tiny_ones() {
        let s = secrets();
        assert_eq!(
            s.mask("- textbox \"Email\": ada@example.com\n- text: hunter22 42"),
            "- textbox \"Email\": {{USER}}\n- text: {{PASS}} 42"
        );
    }

    #[test]
    fn longer_values_mask_first() {
        let s = Secrets::new([
            ("SHORT".to_string(), "secret".to_string()),
            ("LONG".to_string(), "secret-plus".to_string()),
        ]);
        assert_eq!(s.mask("secret-plus secret"), "{{LONG}} {{SHORT}}");
    }

    #[test]
    fn debug_never_shows_values() {
        let shown = format!("{:?}", secrets());
        assert!(shown.contains("PASS"));
        assert!(!shown.contains("hunter22"));
    }

    #[test]
    fn validates_names() {
        assert!(is_valid_name("TEST_USER_PASSWORD"));
        assert!(is_valid_name("_x1"));
        assert!(!is_valid_name("1X"));
        assert!(!is_valid_name("A-B"));
        assert!(!is_valid_name(""));
    }
}
