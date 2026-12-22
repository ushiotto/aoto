import { useCallback, useEffect, useState } from "react";
import { dispatch, getProject, onExternalChange } from "./api";
import { toCli } from "./cli";
import { PianoRoll } from "./PianoRoll";
import type { Command, Project } from "./types";

interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
}

export function App() {
  const [project, setProject] = useState<Project | null>(null);
  const [last, setLast] = useState<LastRun>({ line: "aoto show" });
  /** ピアノロールで開いているクリップ (番号は 1 始まり)。画面だけの状態。 */
  const [selected, setSelected] = useState<{ track: number; scene: number } | null>(null);

  useEffect(() => {
    getProject().then(setProject, (e) => setLast({ line: "aoto show", error: String(e) }));
    return onExternalChange(({ project, command }) => {
      setProject(project);
      setLast({ line: toCli(command), external: true });
    });
  }, []);

  const run = useCallback((command: Command) => {
    const line = toCli(command);
    dispatch(command).then(
      (next) => {
        setProject(next);
        setLast({ line });
      },
      (e) => setLast({ line, error: String(e) }),
    );
  }, []);

  if (!project) return <div className="loading">{last.error ?? "loading…"}</div>;

  return (
    <div className="app">
      <header className="bar">
        <h1>aoto</h1>
        <div className="tempo">
          <button aria-label="テンポを下げる" onClick={() => run({ type: "tempo_set", bpm: project.tempo - 1 })}>
            −
          </button>
          <strong>{project.tempo.toFixed(2)}</strong>
          <span className="dim">BPM</span>
          <button aria-label="テンポを上げる" onClick={() => run({ type: "tempo_set", bpm: project.tempo + 1 })}>
            ＋
          </button>
        </div>
        <div className="spacer" />
        <button onClick={() => run({ type: "undo" })}>Undo</button>
        <button onClick={() => run({ type: "redo" })}>Redo</button>
        <button onClick={() => run({ type: "track_add", name: `Track ${project.tracks.length + 1}` })}>
          + Track
        </button>
        <button onClick={() => run({ type: "scene_add", name: `Scene ${project.scenes.length + 1}` })}>
          + Scene
        </button>
      </header>

      <main className="session">
        {project.tracks.map((track, ti) => (
          <section className="column" key={ti}>
            <div className="head">
              <span>{track.name}</span>
              <span className="dim">{String(ti + 1).padStart(2, "0")}</span>
            </div>
            <div className="slots">
              {track.clips.map((clip, si) => {
                const playing = track.playing === si + 1;
                const isSelected = selected?.track === ti + 1 && selected.scene === si + 1;
                const at = { track: ti + 1, scene: si + 1 };
                return (
                  <button
                    key={si}
                    className={`clip${clip ? "" : " empty"}${playing ? " playing" : ""}${isSelected ? " selected" : ""}`}
                    aria-label={`${track.name} シーン${si + 1} ${clip?.name ?? "空"}`}
                    title={clip ? "クリックで再生して開く" : "クリックで停止。停止中なら新しいクリップを作る"}
                    onClick={() => {
                      if (clip) {
                        setSelected(at);
                        run({ type: "clip_launch", ...at });
                      } else if (track.playing !== null) {
                        run({ type: "track_stop", track: ti + 1 });
                      } else {
                        setSelected(at);
                        run({ type: "clip_set", ...at, name: `Clip ${si + 1}` });
                      }
                    }}
                  >
                    {clip && <span aria-hidden="true">▶</span>}
                    {clip?.name}
                  </button>
                );
              })}
            </div>
            <div className="strip">
              <div className="param">
                <span className="dim">Gain</span>
                <button
                  aria-label={`${track.name} のGainを下げる`}
                  onClick={() => run({ type: "track_set_gain", track: ti + 1, db: track.gain_db - 3 })}
                >
                  −
                </button>
                <strong className={track.gain_db > 0 ? "hot" : undefined}>{track.gain_db.toFixed(0)}</strong>
                <button
                  aria-label={`${track.name} のGainを上げる`}
                  onClick={() => run({ type: "track_set_gain", track: ti + 1, db: track.gain_db + 3 })}
                >
                  ＋
                </button>
              </div>
              <div className="param">
                <span className="dim">Drive</span>
                <button
                  aria-label={`${track.name} のDriveを下げる`}
                  onClick={() => run({ type: "track_set_drive", track: ti + 1, db: track.drive_db - 6 })}
                >
                  −
                </button>
                <strong className={track.drive_db > 0 ? "hot" : undefined}>{track.drive_db.toFixed(0)}</strong>
                <button
                  aria-label={`${track.name} のDriveを上げる`}
                  onClick={() => run({ type: "track_set_drive", track: ti + 1, db: track.drive_db + 6 })}
                >
                  ＋
                </button>
              </div>
            </div>
          </section>
        ))}
        <section className="column scenes">
          <div className="head plain">Scenes</div>
          <div className="slots">
            {project.scenes.map((scene, si) => (
              <button key={si} className="scene" onClick={() => run({ type: "scene_launch", scene: si + 1 })}>
                <span>{scene.name}</span>
                <span className="dim">{si + 1}</span>
              </button>
            ))}
          </div>
          <div className="strip">
            <span className="dim">Limiter OFF</span>
          </div>
        </section>
      </main>

      <PianoRoll project={project} selected={selected} run={run} />

      <footer className="status">
        <span className="dim">CLI</span>
        <span>$ {last.line}</span>
        <span className={last.error ? "error" : "dim"}>{last.error ?? (last.external ? "ok · CLI から" : "ok")}</span>
      </footer>
    </div>
  );
}
