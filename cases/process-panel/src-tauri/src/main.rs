use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Builder, Manager, Runtime, State};

mod discovery;

use discovery::{MacOsProcessSource, RunningProject};

struct WorkingDirectoriesFile(PathBuf);
#[tauri::command]
async fn list_running_projects<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<RunningProject>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = app.state::<WorkingDirectoriesFile>();
        let directories = read_working_directories(&settings.0)?;
        discovery::list_projects(&directories, &app.state::<MacOsProcessSource>())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn list_working_directories(
    settings: State<'_, WorkingDirectoriesFile>,
) -> Result<Vec<String>, String> {
    read_working_directories(&settings.0)
}

fn read_working_directories(path: &Path) -> Result<Vec<String>, String> {
    let contents = match fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };

    serde_json::from_slice(&contents).map_err(|error| error.to_string())
}

#[tauri::command]
fn save_working_directories(
    settings: State<'_, WorkingDirectoriesFile>,
    directories: Vec<String>,
) -> Result<Vec<String>, String> {
    let parent = settings
        .0
        .parent()
        .ok_or("Не удалось определить каталог настроек")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;

    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    serde_json::to_writer(&mut file, &directories).map_err(|error| error.to_string())?;
    file.persist(&settings.0)
        .map_err(|error| error.to_string())?;

    Ok(directories)
}

fn register_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        list_working_directories,
        save_working_directories,
        list_running_projects
    ])
}

fn main() {
    register_commands(Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .manage(MacOsProcessSource {
            scan: Box::new(discovery::scan_macos_processes),
        })
        .setup(|app| {
            let path = app.path().app_data_dir()?.join("working-directories.json");
            app.manage(WorkingDirectoriesFile(path));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run the process panel");
}

#[cfg(test)]
mod tests;
