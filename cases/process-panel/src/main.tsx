import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { RunningProjects } from "./running-projects";
import "./styles.css";

function App() {
  const [directories, setDirectories] = useState<string[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [choosing, setChoosing] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    invoke<string[]>("list_working_directories")
      .then(setDirectories)
      .catch((cause: unknown) => {
        setError(`Не удалось загрузить рабочие каталоги. ${cause}`);
      })
      .finally(() => setLoading(false));
  }, []);

  async function addDirectories() {
    if (!directories || choosing) return;
    setChoosing(true);
    setError("");

    try {
      const selected = await open({
        directory: true,
        multiple: true,
        title: "Выбери рабочие каталоги",
      });
      if (!selected?.length) return;

      const nextDirectories = [...new Set([...directories, ...selected])];
      const saved = await invoke<string[]>("save_working_directories", {
        directories: nextDirectories,
      });
      setDirectories(saved);
    } catch (cause) {
      setError(`Не удалось добавить рабочие каталоги. ${cause}`);
    } finally {
      setChoosing(false);
    }
  }

  return (
    <main className="panel">
      <header className="panel-header">
        <div className="title-mark" aria-hidden="true">▰</div>
        <h1>Панель процессов</h1>
      </header>
      {directories && directories.length > 0 && <RunningProjects directories={directories} />}
      <section aria-labelledby="working-directories" className="settings">
        <div className="settings-header">
          <div>
            <h2 id="working-directories">Рабочие каталоги</h2>
            <p>Каталоги для поиска проектов, запущенных напрямую в macOS.</p>
          </div>
          <button
            type="button"
            disabled={directories === null || choosing}
            onClick={addDirectories}
          >
            <span aria-hidden="true">+</span> Добавить
          </button>
        </div>
        {error && <p className="error" role="alert">{error}</p>}
        {loading && <p className="empty" role="status">Загрузка рабочих каталогов…</p>}
        {directories?.length === 0 && <p className="empty">Рабочие каталоги ещё не выбраны.</p>}
        {directories && directories.length > 0 && (
          <ul aria-label="Список рабочих каталогов">
            {directories.map((path) => <li key={path}>{path}</li>)}
          </ul>
        )}
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
