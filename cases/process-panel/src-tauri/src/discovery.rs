use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    mem::MaybeUninit,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Serialize;

pub(crate) struct MacOsProcessSource {
    pub(crate) scan: Box<dyn Fn() -> Result<Vec<RunningProcess>, String> + Send + Sync>,
}

pub(crate) struct RunningProcess {
    directory: PathBuf,
    pid: u32,
    ports: BTreeSet<u16>,
}

#[derive(Serialize)]
pub(crate) struct RunningProject {
    directory: String,
    status: &'static str,
    instances: Vec<RunningInstance>,
}

#[derive(Serialize)]
struct RunningInstance {
    pid: u32,
    ports: BTreeSet<u16>,
}

pub(crate) fn scan_macos_processes() -> Result<Vec<RunningProcess>, String> {
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN", "-F0pfn"])
        .output()
        .map_err(|error| format!("Не удалось запустить lsof. {error}"))?;

    if !output.status.success() {
        // lsof exits with 1 and no output when nothing matches the selection.
        if output.status.code() == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
            return Ok(Vec::new());
        }
        return Err(format!(
            "Не удалось получить TCP-порты ({}). {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(processes_from_lsof(
        &output.stdout,
        process_current_directory,
    ))
}

pub(crate) fn processes_from_lsof(
    output: &[u8],
    directory_for: impl Fn(u32) -> Option<PathBuf>,
) -> Vec<RunningProcess> {
    let mut ports_by_pid = BTreeMap::<u32, BTreeSet<u16>>::new();
    let mut current_pid = None;

    // Fields end with NUL. lsof adds a newline between process and file sets.
    for field in output.split(|byte| *byte == 0) {
        let field = field.strip_prefix(b"\n").unwrap_or(field);
        if let Some(pid) = field.strip_prefix(b"p") {
            current_pid = std::str::from_utf8(pid)
                .ok()
                .and_then(|pid| pid.parse().ok());
        } else if let (Some(pid), Some(endpoint)) = (current_pid, field.strip_prefix(b"n")) {
            let port = std::str::from_utf8(endpoint)
                .ok()
                .and_then(|endpoint| endpoint.rsplit_once(':'))
                .and_then(|(_, port)| port.parse().ok());

            if let Some(port) = port {
                ports_by_pid.entry(pid).or_default().insert(port);
            }
        }
    }

    ports_by_pid
        .into_iter()
        .filter_map(|(pid, ports)| {
            let directory = directory_for(pid)?;
            Some(RunningProcess {
                directory,
                pid,
                ports,
            })
        })
        .collect()
}

fn process_current_directory(pid: u32) -> Option<PathBuf> {
    let pid = i32::try_from(pid).ok()?;
    let mut info = MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
    let size = size_of::<libc::proc_vnodepathinfo>() as i32;

    // The buffer has the size and alignment required by PROC_PIDVNODEPATHINFO.
    let bytes_written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if bytes_written != size {
        return None;
    }

    // A full-size successful response filled the vnode information structure.
    let info = unsafe { info.assume_init() };
    let path: Vec<u8> = info
        .pvi_cdir
        .vip_path
        .into_iter()
        .flatten()
        .take_while(|byte| *byte != 0)
        .map(|byte| byte as u8)
        .collect();
    let path = PathBuf::from(OsStr::from_bytes(&path));
    path.is_absolute().then_some(path)
}

pub(crate) fn list_projects(
    directories: &[String],
    source: &MacOsProcessSource,
) -> Result<Vec<RunningProject>, String> {
    let roots: Vec<_> = directories
        .iter()
        .filter_map(|path| fs::canonicalize(path).ok())
        .filter(|path| path.is_dir())
        .collect();
    if roots.is_empty() {
        return Ok(Vec::new());
    }

    let mut projects = BTreeMap::<String, Vec<RunningInstance>>::new();
    for process in (source.scan)()? {
        let Some(directory) = project_directory(&process.directory, &roots) else {
            continue;
        };
        let Some(directory) = directory.to_str() else {
            continue;
        };
        projects
            .entry(directory.to_owned())
            .or_default()
            .push(RunningInstance {
                pid: process.pid,
                ports: process.ports,
            });
    }

    Ok(projects
        .into_iter()
        .map(|(directory, instances)| RunningProject {
            directory,
            status: "running",
            instances,
        })
        .collect())
}

fn project_directory<'a>(directory: &'a Path, roots: &[PathBuf]) -> Option<&'a Path> {
    let inside_working_directory = |path: &Path| roots.iter().any(|root| path.starts_with(root));
    if !inside_working_directory(directory) {
        return None;
    }

    let git_root = directory
        .ancestors()
        .take_while(|path| inside_working_directory(path))
        .find(|path| is_git_root(path));

    Some(git_root.unwrap_or(directory))
}

fn is_git_root(directory: &Path) -> bool {
    let marker = directory.join(".git");
    let git_dir = if marker.is_file() {
        // Linked worktrees and submodules point to their metadata via a gitfile.
        let Ok(contents) = fs::read_to_string(&marker) else {
            return false;
        };
        let Some(path) = contents.strip_prefix("gitdir: ") else {
            return false;
        };
        let path = path.trim_end_matches(['\r', '\n']);
        if path.is_empty() {
            return false;
        }
        directory.join(path)
    } else {
        marker
    };
    if !git_dir.join("HEAD").is_file() {
        return false;
    }

    // A linked worktree keeps objects and refs in the shared Git directory.
    let common_dir_file = git_dir.join("commondir");
    let common_dir = if common_dir_file.is_file() {
        let Ok(path) = fs::read_to_string(common_dir_file) else {
            return false;
        };
        git_dir.join(path.trim_end_matches(['\r', '\n']))
    } else {
        git_dir
    };

    common_dir.join("objects").is_dir() && common_dir.join("refs").is_dir()
}
