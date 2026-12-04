use crate::{internal, AppState, Failure, Reply};
use rusqlite::params;
use serde::Serialize;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub repo_id: Option<String>,
    pub worktree_id: Option<String>,
    pub kind: String,
    pub state: String,
    pub pre_head: Option<String>,
    pub post_head: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub error_kind: Option<String>,
}
pub fn begin(
    state: &AppState,
    id: &str,
    kind: &str,
    destination: &str,
    repo_id: Option<&str>,
    pre_head: Option<&str>,
) -> Reply<()> {
    state
        .db
        .lock()
        .map_err(|_| internal())?
        .execute(
            include_str!("activity/start.sql"),
            params![id, repo_id, kind, destination, pre_head],
        )
        .map_err(|_| internal())?;
    Ok(())
}
pub fn finish(
    state: &AppState,
    id: &str,
    status: &str,
    post_head: Option<&str>,
    error_kind: Option<&str>,
    repo_id: Option<&str>,
) -> Reply<()> {
    let updated=state.db.lock().map_err(|_|internal())?.execute(include_str!("activity/finish.sql"),params![id,status,post_head,error_kind,repo_id]).map_err(|_|Failure {kind:"ReconciliationRequired".into(),message:"Git may have finished, but its activity record could not be saved. Refresh and inspect the destination before retrying.".into()})?;
    if updated != 1 {
        return Err(internal());
    }
    Ok(())
}
pub fn list(state: &AppState, repo_id: Option<String>) -> Reply<Vec<Entry>> {
    let db = state.db.lock().map_err(|_| internal())?;
    let mut statement = db
        .prepare(include_str!("activity/list.sql"))
        .map_err(|_| internal())?;
    let rows = statement
        .query_map([repo_id], |r| {
            Ok(Entry {
                id: r.get(0)?,
                repo_id: r.get(1)?,
                worktree_id: r.get(2)?,
                kind: r.get(3)?,
                state: r.get(4)?,
                pre_head: r.get(5)?,
                post_head: r.get(6)?,
                started_at: r.get(7)?,
                finished_at: r.get(8)?,
                error_kind: r.get(9)?,
            })
        })
        .map_err(|_| internal())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|_| internal())
}
