import { useCallback, useEffect, useState, type ReactNode } from "react";
import {
  confirmDiscard,
  dispatch,
  file,
  getView,
  onExternalChange,
  pickFileToOpen,
  pickFileToSave,
  type FileRequest,
  type View,
} from "./api";
import { fileName, requestToCli, toCli } from "./cli";
import { PianoRoll } from "./PianoRoll";
import { formatHz, stepBits, stepCutoff, stepRate, stepResonance } from "./sound";
import type { Command, Distortion, Filter, Instrument, Project } from "./types";

const INSTRUMENTS: Instrument[] = ["saw", "kick", "hat"];
const DISTORTIONS: Distortion[] = ["fold", "clip"];
const FILTERS: Filter[] = ["off", "lowpass", "highpass", "bandpass"];

/** 種類を選ぶ項目。 */
function Choice<T extends string>(props: { label: string; value: T; options: T[]; onChange: (value: T) => void }) {
  return (
    <select aria-label={props.label} value={props.value} onChange={(e) => props.onChange(e.target.value as T)}>
      {props.options.map((o) => (
        <option key={o} value={o}>
          {o}
        </option>
      ))}
    </select>
  );
}

/** − 値 ＋ で動かす項目。`name` には項目名か、種類を選ぶ `Choice` を置く。 */
function Stepper(props: {
  name: ReactNode;
  label: string;
  value: string;
  hot?: boolean;
  onStep: (direction: -1 | 1) => void;
}) {
  return (
    <div className="param">
      {typeof props.name === "string" ? <span className="dim">{props.name}</span> : props.name}
      <button aria-label={`${props.label}を下げる`} onClick={() => props.onStep(-1)}>
        −
      </button>
      <strong className={props.hot ? "hot" : undefined}>{props.value}</strong>
      <button aria-label={`${props.label}を上げる`} onClick={() => props.onStep(1)}>
        ＋
      </button>
    </div>
  );
}

interface LastRun {
  line: string;
  /** CLI など画面の外から実行された */
  external?: boolean;
  error?: string;
}

export function App() {
  const [view, setView] = useState<View | null>(null);
  const [last, setLast] = useState<LastRun>({ line: "aoto show" });
  /** ピアノロールで開いているクリップ (番号は 1 始まり)。画面だけの状態。 */
  const [selected, setSelected] = useState<{ track: number; scene: number } | null>(null);
  const project: Project | null = view?.project ?? null;

  useEffect(() => {
    getView().then(setView, (e) => setLast({ line: "aoto show", error: String(e) }));
    return onExternalChange(({ view, request }) => {
      setView(view);
      // 別のプロジェクトに替わったら、前のプロジェクトで開いていたクリップは閉じる。
      if (request.op === "new" || request.op === "open") setSelected(null);
      setLast({ line: requestToCli(request), external: true });
    });
  }, []);

  const run = useCallback((command: Command) => {
    const line = toCli(command);
    dispatch(command).then(
      (next) => {
        setView(next);
        setLast({ line });
      },
      (e) => setLast({ line, error: String(e) }),
    );
  }, []);

  /** 新規・開く・保存。CLI の `aoto --live new / open / save` と同じ操作。 */
  const runFile = useCallback(async (kind: "new" | "open" | "save" | "save_as") => {
    let line = "aoto --live";
    try {
      const current = await getView();
      if ((kind === "new" || kind === "open") && current.dirty && !(await confirmDiscard())) return;
      let request: FileRequest;
      if (kind === "new") {
        request = { op: "new" };
      } else if (kind === "open") {
        const path = await pickFileToOpen();
        if (path === null) return;
        request = { op: "open", path };
      } else if (kind === "save" && current.path !== null) {
        request = { op: "save", path: null };
      } else {
        const path = await pickFileToSave(current.path);
        if (path === null) return;
        request = { op: "save", path };
      }
      line = requestToCli(request);
      setView(await file(request));
      if (request.op !== "save") setSelected(null);
      setLast({ line });
    } catch (e) {
      setLast({ line, error: String(e) });
    }
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.metaKey || e.altKey || e.ctrlKey) return;
      const key = e.key.toLowerCase();
      if (key === "s") void runFile(e.shiftKey ? "save_as" : "save");
      else if (key === "o" && !e.shiftKey) void runFile("open");
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [runFile]);

  if (!view || !project) return <div className="loading">{last.error ?? "loading…"}</div>;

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
        <div className="file" title={view.path ?? "まだ保存していないプロジェクト"}>
          <strong>{view.path === null ? "未保存" : fileName(view.path)}</strong>
          {view.dirty && (
            <span className="unsaved" aria-label="保存していない変更があります">
              ●
            </span>
          )}
        </div>
        <button onClick={() => void runFile("new")}>New</button>
        <button title="⌘O" onClick={() => void runFile("open")}>
          Open
        </button>
        <button title="⌘S" onClick={() => void runFile("save")}>
          Save
        </button>
        <button title="⇧⌘S" onClick={() => void runFile("save_as")}>
          Save As
        </button>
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
                <span className="dim">Src</span>
                <Choice
                  label={`${track.name} の音源`}
                  value={track.instrument}
                  options={INSTRUMENTS}
                  onChange={(instrument) => run({ type: "track_set_instrument", track: ti + 1, instrument })}
                />
              </div>
              <Stepper
                name="Gain"
                label={`${track.name} のGain`}
                value={track.gain_db.toFixed(0)}
                hot={track.gain_db > 0}
                onStep={(d) => run({ type: "track_set_gain", track: ti + 1, db: track.gain_db + d * 3 })}
              />
              <Stepper
                name={
                  <Choice
                    label={`${track.name} の歪みの種類`}
                    value={track.distortion}
                    options={DISTORTIONS}
                    onChange={(distortion) => run({ type: "track_set_distortion", track: ti + 1, distortion })}
                  />
                }
                label={`${track.name} のDrive`}
                value={track.drive_db.toFixed(0)}
                hot={track.drive_db > 0}
                onStep={(d) => run({ type: "track_set_drive", track: ti + 1, db: track.drive_db + d * 6 })}
              />
              <Stepper
                name="Bits"
                label={`${track.name} のビット数`}
                value={track.crush_bits === 0 ? "off" : String(track.crush_bits)}
                hot={track.crush_bits > 0}
                onStep={(d) =>
                  run({ type: "track_set_crush_bits", track: ti + 1, bits: stepBits(track.crush_bits, d) })
                }
              />
              <Stepper
                name="Rate"
                label={`${track.name} のクラッシャーのレート`}
                value={track.crush_rate_hz === 0 ? "off" : formatHz(track.crush_rate_hz)}
                hot={track.crush_rate_hz > 0}
                onStep={(d) =>
                  run({ type: "track_set_crush_rate", track: ti + 1, hz: stepRate(track.crush_rate_hz, d) })
                }
              />
              <Stepper
                name={
                  <Choice
                    label={`${track.name} のフィルター`}
                    value={track.filter}
                    options={FILTERS}
                    onChange={(filter) => run({ type: "track_set_filter", track: ti + 1, filter })}
                  />
                }
                label={`${track.name} のカットオフ`}
                value={formatHz(track.cutoff_hz)}
                onStep={(d) => run({ type: "track_set_cutoff", track: ti + 1, hz: stepCutoff(track.cutoff_hz, d) })}
              />
              <Stepper
                name="Reso"
                label={`${track.name} のレゾナンス`}
                value={track.resonance.toFixed(1)}
                onStep={(d) =>
                  run({ type: "track_set_resonance", track: ti + 1, amount: stepResonance(track.resonance, d) })
                }
              />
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
