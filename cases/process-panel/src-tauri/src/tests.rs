use std::{
    collections::BTreeMap,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindow, WebviewWindowBuilder,
};

use super::{discovery, register_commands, MacOsProcessSource, WorkingDirectoriesFile};

fn start_app(settings: &Path) -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    start_app_with_processes(settings, || Ok(Vec::new()))
}

fn start_app_with_processes(
    settings: &Path,
    source: impl Fn() -> Result<Vec<discovery::RunningProcess>, String> + Send + Sync + 'static,
) -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = register_commands(mock_builder())
        .manage(MacOsProcessSource {
            scan: Box::new(source),
        })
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

#[test]
fn projects_group_listening_ports_by_process_and_nearest_git_root() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path().canonicalize().unwrap();
    let work = root.join("work");
    let project = work.join("outer/inner");
    let launch = project.join("server");
    let standalone = work.join("Клиенты");
    let outside = root.join("work-other/server");
    for directory in [&launch, &standalone, &outside] {
        std::fs::create_dir_all(directory).unwrap();
    }
    for repo in [work.join("outer"), project.clone(), root.clone()] {
        let git_dir = repo.join(".git");
        std::fs::create_dir_all(git_dir.join("objects")).unwrap();
        std::fs::create_dir(git_dir.join("refs")).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    }

    let incomplete_marker = launch.join(".git");
    std::fs::create_dir(&incomplete_marker).unwrap();
    std::fs::write(incomplete_marker.join("HEAD"), "ref: refs/heads/main\n").unwrap();

    let listeners = concat!(
        "p41\0\nf7\0n127.0.0.1:8001\0\nf8\0n[::1]:8002\0\nf9\0n*:8001\0\n",
        "p42\0\nf3\0n*:8003\0\n",
        "p43\0\nf3\0n*:9000\0\n",
        "p44\0\nf3\0n*:9001\0\n",
        "p45\0\nf3\0n*:9002\0\n",
    );
    let launch_directories = BTreeMap::from([
        (41, launch),
        (42, project.clone()),
        (43, standalone.clone()),
        (44, outside),
    ]);
    let (_app, window) = start_app_with_processes(&root.join("settings.json"), move || {
        Ok(discovery::processes_from_lsof(
            listeners.as_bytes(),
            |pid| launch_directories.get(&pid).cloned(),
        ))
    });
    invoke(
        &window,
        "save_working_directories",
        json!({ "directories": [work] }),
    );

    assert_eq!(
        invoke(&window, "list_running_projects", json!({})),
        json!([
            {
                "directory": project,
                "status": "running",
                "instances": [
                    { "pid": 41, "ports": [8001, 8002] },
                    { "pid": 42, "ports": [8003] }
                ]
            },
            {
                "directory": standalone,
                "status": "running",
                "instances": [{ "pid": 43, "ports": [9000] }]
            }
        ])
    );
}

#[test]
fn refreshing_projects_reads_the_current_macos_snapshot() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path().canonicalize().unwrap();
    let project = root.join("server");
    std::fs::create_dir(&project).unwrap();
    let launch = project.clone();
    let running = std::sync::Arc::new(AtomicBool::new(false));
    let source_running = running.clone();
    let (_app, window) = start_app_with_processes(&root.join("settings.json"), move || {
        let listeners = if source_running.load(Ordering::Relaxed) {
            b"p51\0\nf3\0n*:8080\0\n".as_slice()
        } else {
            b""
        };
        Ok(discovery::processes_from_lsof(listeners, |_| {
            Some(launch.clone())
        }))
    });

    invoke(
        &window,
        "save_working_directories",
        json!({ "directories": [root] }),
    );
    assert_eq!(
        invoke(&window, "list_running_projects", json!({})),
        json!([])
    );

    running.store(true, Ordering::Relaxed);
    assert_eq!(
        invoke(&window, "list_running_projects", json!({})),
        json!([{
            "directory": project,
            "status": "running",
            "instances": [{ "pid": 51, "ports": [8080] }]
        }])
    );

    running.store(false, Ordering::Relaxed);
    assert_eq!(
        invoke(&window, "list_running_projects", json!({})),
        json!([])
    );
}
