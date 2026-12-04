use crate::{internal, AppState, Failure, Reply};
use gitdesk_core::preferences::{self, Value as DomainValue};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scope {
    pub kind: String,
    pub id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    pub key: String,
    pub value: Option<Value>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveSetting {
    pub value: Value,
    pub source: String,
    pub scope_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema_version: u32,
    pub revision: i64,
    pub profile_id: String,
    pub settings: BTreeMap<String, EffectiveSetting>,
}
fn invalid(message: &str) -> Failure {
    Failure {
        kind: "Validation".into(),
        message: message.into(),
    }
}
fn json(value: DomainValue) -> Value {
    match value {
        DomainValue::Text(v) => Value::String(v),
        DomainValue::Integer(v) => Value::from(v),
    }
}
fn domain(value: &Value) -> Reply<DomainValue> {
    match value { Value::String(v) => Ok(DomainValue::Text(v.clone())), Value::Number(v) => v.as_i64().map(DomainValue::Integer).ok_or_else(||invalid("Expected an integer value.")), _ => Err(invalid("Expected a supported settings value. Secrets and executable expressions are not allowed.")) }
}
fn check_profile(db: &Connection, profile_id: &str) -> Reply<()> {
    if profile_id.len() > 100 {
        return Err(invalid("Invalid profile identifier."));
    }
    let found: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM preference_profiles WHERE id=?1)",
            [profile_id],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    if found {
        Ok(())
    } else {
        Err(invalid("This preference profile does not exist."))
    }
}
pub fn snapshot(db: &Connection, profile_id: &str) -> Reply<Snapshot> {
    check_profile(db, profile_id)?;
    let mut settings: BTreeMap<String, EffectiveSetting> = preferences::registry()
        .into_iter()
        .map(|d| {
            (
                d.key.into(),
                EffectiveSetting {
                    value: json((d.default)()),
                    source: "default".into(),
                    scope_id: None,
                },
            )
        })
        .collect();
    let mut statement = db
        .prepare(include_str!("preferences/read.sql"))
        .map_err(|_| internal())?;
    let rows = statement
        .query_map([profile_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|_| internal())?;
    for row in rows {
        let (scope, id, key, raw) = row.map_err(|_| internal())?;
        if !settings.contains_key(&key) {
            continue;
        }
        let value:Value=serde_json::from_str(&raw).map_err(|_|invalid("A stored preference is invalid. Restore a valid settings backup before changing preferences."))?;
        preferences::validate(&key, &domain(&value)?, &scope).map_err(invalid)?;
        settings.insert(
            key,
            EffectiveSetting {
                value,
                source: scope,
                scope_id: Some(id),
            },
        );
    }
    let revision = db
        .query_row(
            "SELECT revision FROM preference_revision WHERE singleton=1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    Ok(Snapshot {
        schema_version: 1,
        revision,
        profile_id: profile_id.into(),
        settings,
    })
}
pub fn batch(
    state: &AppState,
    profile_id: &str,
    scope: Scope,
    expected_revision: i64,
    changes: Vec<Change>,
) -> Reply<Snapshot> {
    if changes.is_empty() || changes.len() > 32 || expected_revision < 0 {
        return Err(invalid(
            "Provide between 1 and 32 changes with a valid revision.",
        ));
    }
    if scope.kind != "application" && scope.kind != "profile" {
        return Err(invalid("This settings scope is not implemented yet."));
    }
    if (scope.kind == "application" && scope.id != "application")
        || (scope.kind == "profile" && scope.id != profile_id)
    {
        return Err(invalid(
            "Settings scope does not match the selected profile.",
        ));
    }
    let mut keys = HashSet::new();
    for change in &changes {
        if !keys.insert(&change.key) {
            return Err(invalid("A setting appears more than once in the batch."));
        }
        let definition = preferences::registry()
            .into_iter()
            .find(|d| d.key == change.key)
            .ok_or_else(|| invalid("Unknown setting key."))?;
        let value = change
            .value
            .clone()
            .unwrap_or_else(|| json((definition.default)()));
        preferences::validate(&change.key, &domain(&value)?, &scope.kind).map_err(invalid)?;
        if change.key == "git.defaultInitBranch" && change.value.is_some() {
            state.ensure_runtime()?;
            state.runner.run(
                None,
                [
                    "check-ref-format",
                    "--branch",
                    value
                        .as_str()
                        .ok_or_else(|| invalid("Expected a branch name."))?,
                ],
                &gitdesk_core::Cancellation::default(),
            )?;
        }
    }
    let mut db = state.db.lock().map_err(|_| internal())?;
    check_profile(&db, profile_id)?;
    let runtime_changed = changes
        .iter()
        .any(|change| change.key == "git.executable" || change.key.starts_with("network."));
    let configuration = if runtime_changed {
        if state
            .operations
            .lock()
            .map_err(|_| internal())?
            .values()
            .any(|operation| operation.status.state == "running")
        {
            return Err(invalid(
                "Finish or cancel active operations before changing Git or network settings.",
            ));
        }
        let mut candidate = snapshot(&db, profile_id)?;
        for change in &changes {
            if change.key == "git.executable" || change.key.starts_with("network.") {
                let definition = preferences::registry()
                    .into_iter()
                    .find(|d| d.key == change.key)
                    .ok_or_else(|| invalid("Unknown runtime setting."))?;
                candidate
                    .settings
                    .get_mut(&change.key)
                    .ok_or_else(internal)?
                    .value = change
                    .value
                    .clone()
                    .unwrap_or_else(|| json((definition.default)()));
            }
        }
        Some(runtime_configuration(&candidate)?)
    } else {
        None
    };
    let persist = || -> Reply<Snapshot> {
        let transaction = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| internal())?;
        if transaction
            .execute(
                include_str!("preferences/revision.sql"),
                [expected_revision],
            )
            .map_err(|_| internal())?
            != 1
        {
            return Err(Failure { kind:"RevisionConflict".into(),message:"Preferences changed in another window. Reload preferences and try again; your values were not applied.".into() });
        }
        for change in changes {
            if let Some(value) = change.value {
                transaction
                    .execute(
                        include_str!("preferences/write.sql"),
                        params![scope.kind, scope.id, change.key, value.to_string()],
                    )
                    .map_err(|_| internal())?;
            } else {
                transaction
                    .execute(
                        include_str!("preferences/reset.sql"),
                        params![scope.kind, scope.id, change.key],
                    )
                    .map_err(|_| internal())?;
            }
        }
        let result = snapshot(&transaction, profile_id)?;
        transaction.commit().map_err(|_| internal())?;
        Ok(result)
    };
    let result = if let Some(configuration) = configuration {
        state.runner.reconfigure(configuration, persist)?
    } else {
        persist()?
    };
    if runtime_changed {
        *state.runtime_error.lock().map_err(|_| internal())? = None;
    }
    Ok(result)
}
pub fn runtime_configuration(
    snapshot: &Snapshot,
) -> Reply<gitdesk_core::runtime::RuntimeConfiguration> {
    let text = |key: &str| -> Reply<String> {
        snapshot
            .settings
            .get(key)
            .and_then(|entry| entry.value.as_str())
            .map(str::to_owned)
            .ok_or_else(|| invalid("Stored runtime configuration is invalid."))
    };
    let executable = text("git.executable")?;
    let proxy = text("network.proxy")?;
    let ca = text("network.caFile")?;
    Ok(gitdesk_core::runtime::RuntimeConfiguration {
        executable: std::path::PathBuf::from(if executable.is_empty() {
            "git"
        } else {
            &executable
        }),
        network: gitdesk_core::runtime::NetworkPolicy {
            offline: text("network.mode")? == "offline",
            proxy: if proxy.is_empty() { None } else { Some(proxy) },
            bypass: text("network.bypass")?
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect(),
            ca_file: if ca.is_empty() { None } else { Some(ca.into()) },
        },
    })
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Archive {
    pub schema_version: u32,
    pub scope_type: String,
    pub settings: BTreeMap<String, Value>,
}
pub fn archive(snapshot: &Snapshot, scope: &Scope) -> Reply<String> {
    if (scope.kind != "application" && scope.kind != "profile")
        || (scope.kind == "application" && scope.id != "application")
        || (scope.kind == "profile" && scope.id != snapshot.profile_id)
    {
        return Err(invalid("Export scope does not match the selected profile."));
    }

    let settings = preferences::registry()
        .into_iter()
        .filter(|d| d.sensitivity == "public" && d.scopes.contains(&scope.kind.as_str()))
        .map(|d| (d.key.to_owned(), snapshot.settings[d.key].value.clone()))
        .collect();
    serde_json::to_string_pretty(&Archive {
        schema_version: 1,
        scope_type: scope.kind.clone(),
        settings,
    })
    .map_err(|_| internal())
}
pub fn import_archive(text: &str, scope: &Scope) -> Reply<Vec<Change>> {
    if text.len() > 256 * 1024 {
        return Err(invalid("Settings backup exceeds 256 KiB."));
    }
    let archive: Archive = serde_json::from_str(text)
        .map_err(|_| invalid("Unsupported or malformed settings backup."))?;
    if archive.schema_version != 1
        || archive.scope_type != scope.kind
        || archive.settings.is_empty()
        || archive.settings.len() > 32
    {
        return Err(invalid(
            "Backup schema, scope or setting count is not supported.",
        ));
    }
    archive
        .settings
        .into_iter()
        .map(|(key, value)| {
            let definition = preferences::registry()
                .into_iter()
                .find(|d| d.key == key && d.sensitivity == "public")
                .ok_or_else(|| {
                    invalid("Backup contains unknown or sensitive settings. Nothing was applied.")
                })?;
            preferences::validate(definition.key, &domain(&value)?, &scope.kind)
                .map_err(invalid)?;
            Ok(Change {
                key,
                value: Some(value),
            })
        })
        .collect()
}
