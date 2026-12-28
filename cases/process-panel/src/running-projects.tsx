import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

type RunningProject = {
  directory: string;
  status: "running";
  instances: { pid: number; ports: number[] }[];
};

type Scan = { state: "loading" }
  | { state: "error"; message: string }
  | { state: "ready"; projects: RunningProject[] };

export function RunningProjects({ directories }: { directories: string[] }) {
  const [scan, setScan] = useState<Scan>({ state: "loading" });
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    let active = true;
    setScan({ state: "loading" });
    invoke<RunningProject[]>("list_running_projects")
      .then((projects) => {
        if (active) setScan({ state: "ready", projects });
      })
      .catch((cause: unknown) => {
        if (active) setScan({ state: "error", message: String(cause) });
      });
    return () => {
      active = false;
    };
  }, [directories, refresh]);

  return (
    <section className="settings" aria-labelledby="running-projects">
      <div className="settings-header">
        <h2 id="running-projects">Запущенные проекты</h2>
        <button
          type="button"
          disabled={scan.state === "loading"}
          onClick={() => setRefresh((previous) => previous + 1)}
        >
          Обновить
        </button>
      </div>
      {scan.state === "loading" && <p className="empty" role="status">Проверяю запуски…</p>}
      {scan.state === "error" && (
        <p className="error" role="alert">Не удалось проверить запуски. {scan.message}</p>
      )}
      {scan.state === "ready" && (
        scan.projects.length === 0
          ? <p className="empty">В рабочих каталогах нет запущенных серверов.</p>
          : <ProjectsTable projects={scan.projects} />
      )}
    </section>
  );
}

function ProjectsTable({ projects }: { projects: RunningProject[] }) {
  const statusLabels = { running: "Работает" };

  return (
    <table className="projects-table" aria-labelledby="running-projects">
      <thead>
        <tr>
          <th scope="col">Проект</th>
          <th scope="col">Статус</th>
          <th scope="col">Порты экземпляров</th>
        </tr>
      </thead>
      <tbody>
        {projects.map((project) => (
          <tr key={project.directory}>
            <th scope="row" className="project-directory">{project.directory}</th>
            <td className="project-status">{statusLabels[project.status]}</td>
            <td>
              <ul className="project-instances">
                {project.instances.map(({ pid, ports }) => (
                  <li key={pid}>PID {pid} · {ports.join(", ")}</li>
                ))}
              </ul>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
