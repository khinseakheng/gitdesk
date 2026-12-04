use crate::{Failure, Reply};
use tauri_plugin_dialog::DialogExt;

fn selected_path(selection: tauri_plugin_dialog::FilePath) -> Reply<String> {
    selection
        .into_path()
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
        .ok_or_else(|| Failure {
            kind: "UnsupportedPath".into(),
            message:
                "This path cannot be represented by the current path input. Choose a UTF-8 path."
                    .into(),
        })
}

/// Selecting a file does not run it. Applying settings requires a separate trust decision.
#[tauri::command]
pub async fn git_pick_executable(window: tauri::WebviewWindow) -> Reply<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let picker = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Choose a Git executable");
        #[cfg(windows)]
        let picker = picker.add_filter("Git executable", &["exe"]);
        picker.blocking_pick_file().map(selected_path).transpose()
    })
    .await
    .map_err(|_| Failure {
        kind: "FilePicker".into(),
        message: "The file picker could not open. Enter the executable path manually or try again."
            .into(),
    })?
}

/// Folder selection only. Opening and validating Git remain separate user actions.
#[tauri::command]
pub async fn repo_pick_folder(window: tauri::WebviewWindow) -> Reply<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let selected = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Choose a repository folder")
            .blocking_pick_folder();
        selected.map(selected_path).transpose()
    })
    .await
    .map_err(|_| Failure {
        kind: "FolderPicker".into(),
        message:
            "The folder picker could not open. Enter the repository path manually or try again."
                .into(),
    })?
}
