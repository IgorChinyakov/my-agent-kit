use std::path::Path;

use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindow, WebviewWindowBuilder,
};

use super::{register_commands, WorkingDirectoriesFile};

fn start_app(settings: &Path) -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = register_commands(mock_builder())
        .manage(WorkingDirectoriesFile(settings.to_path_buf()))
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();

    (app, window)
}

fn invoke(window: &WebviewWindow<MockRuntime>, command: &str, payload: Value) -> Value {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(payload),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .unwrap()
    .deserialize()
    .unwrap()
}

#[test]
fn chosen_working_directories_survive_an_app_restart() {
    let data = tempfile::tempdir().unwrap();
    let settings = data.path().join("app-data/working-directories.json");
    let first = data.path().join("Клиенты");
    let second = data.path().join("Local projects");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    let directories = json!([first, second]);

    {
        let (_app, window) = start_app(&settings);
        assert_eq!(
            invoke(&window, "list_working_directories", json!({})),
            json!([])
        );
        assert_eq!(
            invoke(
                &window,
                "save_working_directories",
                json!({ "directories": directories })
            ),
            directories
        );
    }

    let (_app, window) = start_app(&settings);
    assert_eq!(
        invoke(&window, "list_working_directories", json!({})),
        directories
    );
}
