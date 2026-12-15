//! Which origins a run may navigate to.

use url::Url;

/// Normalize an origin or URL to `scheme://host[:port]`, dropping default ports.
pub fn origin_of(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    Some(parsed.origin().ascii_serialization())
}

/// The set of origins a run may visit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    /// Empty means unrestricted.
    origins: Vec<String>,
}

impl Scope {
    /// `origins` must already be valid; see [`origin_of`].
    pub fn new(origins: impl IntoIterator<Item = String>) -> Self {
        let mut origins: Vec<String> = origins.into_iter().filter_map(|o| origin_of(&o)).collect();
        origins.dedup();
        Self { origins }
    }

    pub fn origins(&self) -> &[String] {
        &self.origins
    }

    /// Resolve `target` (absolute, or relative to `current`) and check it.
    /// Returns the absolute URL to visit, or why it is refused.
    pub fn check_navigation(&self, current: &str, target: &str) -> Result<String, String> {
        let resolved = match Url::parse(target) {
            Ok(u) => u,
            Err(url::ParseError::RelativeUrlWithoutBase) => Url::parse(current)
                .and_then(|base| base.join(target))
                .map_err(|e| format!("cannot navigate to `{target}`: {e}"))?,
            Err(e) => return Err(format!("cannot navigate to `{target}`: {e}")),
        };
        let resolved = resolved.to_string();
        if self.origins.is_empty() {
            return Ok(resolved);
        }
        match origin_of(&resolved) {
            Some(o) if self.origins.contains(&o) => Ok(resolved),
            _ => Err(format!(
                "navigation to {resolved} blocked: outside the allowed origins ({})",
                self.origins.join(", ")
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_normalized() {
        assert_eq!(
            origin_of("HTTPS://Example.com:443/a?b").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            origin_of("http://localhost:3000").unwrap(),
            "http://localhost:3000"
        );
        assert!(origin_of("file:///etc/passwd").is_none());
        assert!(origin_of("nonsense").is_none());
    }

    #[test]
    fn checks_and_resolves_navigation() {
        let scope = Scope::new(["http://localhost:3000/".to_string()]);
        let here = "http://localhost:3000/shop/cart";
        assert_eq!(
            scope.check_navigation(here, "/checkout").unwrap(),
            "http://localhost:3000/checkout"
        );
        assert_eq!(
            scope
                .check_navigation(here, "http://localhost:3000/x")
                .unwrap(),
            "http://localhost:3000/x"
        );
        let err = scope
            .check_navigation(here, "https://evil.example/")
            .unwrap_err();
        assert!(err.contains("blocked"), "{err}");
        assert!(scope
            .check_navigation(here, "http://localhost:3001/")
            .is_err());
        assert!(scope.check_navigation(here, "javascript:alert(1)").is_err());
    }

    #[test]
    fn empty_scope_allows_everything() {
        let scope = Scope::default();
        assert!(scope
            .check_navigation("about:blank", "https://anywhere.example/")
            .is_ok());
    }
}
