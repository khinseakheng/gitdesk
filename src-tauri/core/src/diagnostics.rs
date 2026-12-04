//! Closed projections for diagnostics. Never redact a raw log and assume it is safe.
pub fn operation_kind(value: &str) -> &'static str {
    match value {
        "clone" => "clone",
        "init" => "init",
        "fetch" => "fetch",
        "stage" => "stage",
        "unstage" => "unstage",
        "commit" => "commit",
        "amend" => "amend",
        "branch_create" => "branch_create",
        "fast_forward" => "fast_forward",
        "push" => "push",
        "remote_branch_delete" => "remote_branch_delete",
        "tag_push" => "tag_push",
        "tag_create" => "tag_create",
        "tag_annotate" => "tag_annotate",
        "tag_delete" => "tag_delete",
        "remote_tag_delete" => "remote_tag_delete",
        "conflict_reopen" => "conflict_reopen",
        "remote_prune" => "remote_prune",
        "remote_config" => "remote_config",
        "branch_switch" => "branch_switch",
        "branch_rename" => "branch_rename",
        "branch_delete" => "branch_delete",
        "branch_upstream" => "branch_upstream",
        "stage_hunk" => "stage_hunk",
        "unstage_hunk" => "unstage_hunk",
        "stage_lines" => "stage_lines",
        "unstage_lines" => "unstage_lines",
        _ => "other",
    }
}
pub fn operation_state(value: &str) -> &'static str {
    match value {
        "running" => "running",
        "completed" => "completed",
        "failed" => "failed",
        "cancelled" => "cancelled",
        "needs_review" => "needs_review",
        "reviewed" => "reviewed",
        _ => "unknown",
    }
}
pub fn error_kind(value: &str) -> &'static str {
    match value {
        "Unavailable" => "Unavailable",
        "NotRepository" => "NotRepository",
        "InvalidInput" => "InvalidInput",
        "DestinationExists" => "DestinationExists",
        "Cancelled" => "Cancelled",
        "Timeout" => "Timeout",
        "Locked" => "Locked",
        "Authentication" => "Authentication",
        "Git" => "Git",
        "Io" => "Io",
        "OutputLimit" => "OutputLimit",
        "NetworkDisabled" => "NetworkDisabled",
        "UntrustedConfiguration" => "UntrustedConfiguration",
        "AppInterrupted" => "AppInterrupted",
        "Storage" => "Storage",
        "Validation" => "Validation",
        "ReconciliationRequired" => "ReconciliationRequired",
        _ => "Other",
    }
}
pub fn object_id(value: &str) -> Option<&str> {
    if (4..=128).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(value)
    } else {
        None
    }
}
pub fn repository_id(value: &str) -> Option<&str> {
    if !value.is_empty() && value.len() <= 20 && value.bytes().all(|byte| byte.is_ascii_digit()) {
        Some(value)
    } else {
        None
    }
}
pub fn operation_id(value: &str) -> Option<&str> {
    let (kind, suffix) = value.split_once('-')?;
    if operation_kind(kind) == "other"
        || suffix.is_empty()
        || suffix.len() > 64
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
    {
        None
    } else {
        Some(value)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hostile_messages_paths_and_credentials_cannot_enter_projection() {
        let secret = "https://user:password@host/private/file";
        assert_eq!(operation_kind(secret), "other");
        assert_eq!(operation_state(secret), "unknown");
        assert_eq!(error_kind(secret), "Other");
        assert!(object_id(secret).is_none());
        assert!(repository_id(secret).is_none());
        assert!(operation_id(secret).is_none());
    }
    #[test]
    fn valid_identifiers_and_variable_length_objects_survive() {
        assert_eq!(operation_id("clone-123456789-4"), Some("clone-123456789-4"));
        assert_eq!(repository_id("12"), Some("12"));
        assert!(object_id(&"a".repeat(64)).is_some());
        assert!(object_id(&"b".repeat(128)).is_some());
    }
}
