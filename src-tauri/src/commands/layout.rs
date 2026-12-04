use crate::{internal, AppState, Failure, Reply};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{Emitter, State};
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Layout {
    sidebar_width: u16,
    inspector_width: u16,
    window: Option<Bounds>,
    maximized: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    schema_version: u32,
    revision: i64,
    profile_id: String,
    workspace_id: String,
    window_id: String,
    data: Layout,
}
fn invalid(message: &str) -> Failure {
    Failure {
        kind: "Validation".into(),
        message: message.into(),
    }
}
fn context(state: &AppState, profile: &str, workspace: &str, window: &str) -> Reply<()> {
    if workspace != "personal" || window != "main" {
        return Err(invalid(
            "Only the current Personal workspace and main window are available.",
        ));
    }
    let db = state.db.lock().map_err(|_| internal())?;
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM preference_profiles WHERE id=?1)",
            [profile],
            |r| r.get(0),
        )
        .map_err(|_| internal())?;
    if !exists {
        return Err(invalid("Layout profile does not exist."));
    }
    Ok(())
}
fn validate(layout: &Layout) -> Reply<()> {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../src/shared/layout/schema.json"))
            .map_err(|_| internal())?;
    let limit = |key: &str| schema["limits"][key].as_i64().unwrap_or(0);
    if !(limit("sidebarMin")..=limit("sidebarMax")).contains(&i64::from(layout.sidebar_width))
        || !(limit("inspectorMin")..=limit("inspectorMax"))
            .contains(&i64::from(layout.inspector_width))
    {
        return Err(invalid("Panel widths are outside supported bounds."));
    }
    if let Some(window) = &layout.window {
        if i64::from(window.x).abs() > limit("coordinateMax")
            || i64::from(window.y).abs() > limit("coordinateMax")
            || window.width == 0
            || window.height == 0
            || i64::from(window.width) > limit("windowMax")
            || i64::from(window.height) > limit("windowMax")
        {
            return Err(invalid("Saved window bounds are invalid."));
        }
    }
    Ok(())
}
#[tauri::command]
pub fn layout_get(
    profile_id: String,
    workspace_id: String,
    window_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<Snapshot> {
    context(&state, &profile_id, &workspace_id, &window_id)?;
    let db = state.db.lock().map_err(|_| internal())?;
    let row: Option<(String, i64)> = db
        .query_row(
            include_str!("../storage/layout/read.sql"),
            params![profile_id, workspace_id, window_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| internal())?;
    let (data, revision) = if let Some((json, revision)) = row {
        (
            serde_json::from_str(&json).map_err(|_| {
                invalid("Saved layout is invalid. Other workspace data was retained.")
            })?,
            revision,
        )
    } else {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../../src/shared/layout/schema.json"))
                .map_err(|_| internal())?;
        (
            serde_json::from_value(schema["defaults"].clone()).map_err(|_| internal())?,
            0,
        )
    };
    validate(&data)?;
    Ok(Snapshot {
        schema_version: 1,
        revision,
        profile_id,
        workspace_id,
        window_id,
        data,
    })
}
#[tauri::command]
pub fn layout_set(
    profile_id: String,
    workspace_id: String,
    window_id: String,
    expected_revision: i64,
    data: Layout,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<Snapshot> {
    context(&state, &profile_id, &workspace_id, &window_id)?;
    validate(&data)?;
    if !(0..i64::MAX).contains(&expected_revision) {
        return Err(invalid("Invalid layout revision."));
    }
    let updated = state
        .db
        .lock()
        .map_err(|_| internal())?
        .execute(
            include_str!("../storage/layout/write.sql"),
            params![
                profile_id,
                workspace_id,
                window_id,
                serde_json::to_string(&data).map_err(|_| internal())?,
                expected_revision
            ],
        )
        .map_err(|_| internal())?;
    if updated != 1 {
        return Err(Failure{kind:"RevisionConflict".into(),message:"Layout changed in another window. Reload before saving; previous layout was retained.".into()});
    }
    let _=app.emit("layout_changed",serde_json::json!({"profileId":profile_id,"workspaceId":workspace_id,"windowId":window_id,"revision":expected_revision+1}));
    Ok(Snapshot {
        schema_version: 1,
        revision: expected_revision + 1,
        profile_id,
        workspace_id,
        window_id,
        data,
    })
}
