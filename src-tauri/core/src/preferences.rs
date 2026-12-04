//! Canonical-schema-derived, dependency-free validation used by desktop settings IPC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Integer(i64),
}
pub struct Definition {
    pub key: &'static str,
    pub kind: &'static str,
    pub default: fn() -> Value,
    pub choices: &'static [&'static str],
    pub scopes: &'static [&'static str],
    pub min: i64,
    pub max: i64,
    pub max_length: usize,
    pub label: &'static str,
    pub description: &'static str,
    pub sensitivity: &'static str,
    pub apply_mode: &'static str,
    pub reference: &'static str,
    pub schema_version: u32,
}
include!("preferences_generated.rs");
pub fn validate(key: &str, value: &Value, scope: &str) -> std::result::Result<(), &'static str> {
    let definition = registry()
        .into_iter()
        .find(|d| d.key == key)
        .ok_or("Unknown setting key.")?;
    if !["public", "local-path", "connection"].contains(&definition.sensitivity) {
        return Err("Secrets must use the OS credential store.");
    }
    if !definition.scopes.contains(&scope) {
        return Err("This scope is not supported for this setting.");
    }
    match (definition.kind, value) {
        ("enum", Value::Text(text)) if definition.choices.contains(&text.as_str()) => Ok(()),
        ("integer", Value::Integer(number))
            if *number >= definition.min && *number <= definition.max =>
        {
            Ok(())
        }
        ("executable" | "ca-file" | "proxy" | "bypass", Value::Text(text))
            if text.len() <= definition.max_length && !text.chars().any(char::is_control) =>
        {
            Ok(())
        }
        ("branch", Value::Text(text))
            if text.len() <= definition.max_length && valid_branch(text) =>
        {
            Ok(())
        }
        _ => Err("The value is not valid for this setting."),
    }
}
pub fn valid_branch(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text != "@"
        && !text.ends_with('.')
        && !text.contains("..")
        && !text.contains("@{")
        && !text
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
        && text
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_valid_and_keys_are_unique() {
        let mut keys = std::collections::HashSet::new();
        for definition in registry() {
            assert!(keys.insert(definition.key));
            for scope in definition.scopes {
                assert_eq!(
                    validate(definition.key, &(definition.default)(), scope),
                    Ok(())
                );
            }
        }
    }
    #[test]
    fn rejects_unknown_invalid_scope_type_and_range() {
        for (key, value, scope) in [
            ("secret.token", Value::Text("x".into()), "profile"),
            ("appearance.mode", Value::Text("<script>".into()), "profile"),
            ("appearance.mode", Value::Integer(1), "profile"),
            ("appearance.mode", Value::Text("dark".into()), "repository"),
            ("appearance.scale", Value::Integer(151), "profile"),
            ("appearance.scale", Value::Integer(79), "profile"),
            (
                "git.defaultInitBranch",
                Value::Text("--help".into()),
                "profile",
            ),
        ] {
            assert!(validate(key, &value, scope).is_err());
        }
    }
    #[test]
    fn validates_branch_components_without_running_code() {
        for valid in ["main", "feature/start", "日本/start", "release-v1"] {
            assert!(valid_branch(valid));
        }
        for invalid in [
            "",
            "-x",
            "a..b",
            "a/.hidden",
            "x.lock",
            "x/",
            "a b",
            "a@{b",
            "a\\b",
            "a\nb",
        ] {
            assert!(!valid_branch(invalid), "{invalid}");
        }
    }
}
