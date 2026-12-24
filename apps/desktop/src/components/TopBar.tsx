import type { View } from "../api";
import { fileName } from "../logic/cli";
import type { FileAction } from "../logic/session";
import { addScene, addTrack, formatTempo, REDO, stepTempo, UNDO } from "../logic/trackCommands";
import type { Command } from "../types";

interface Props {
  view: View;
  run: (command: Command) => void;
  runFile: (action: FileAction) => void;
}

/** 上の帯: テンポ、開いているファイル、新規・開く・保存、Undo/Redo、トラックとシーンの追加。 */
export function TopBar({ view, run, runFile }: Props) {
  const { project } = view;
  return (
    <header className="bar">
      <h1>aoto</h1>
      <div className="tempo">
        <button
          aria-label="テンポを下げる"
          onClick={() => {
            run(stepTempo(project, -1));
          }}
        >
          −
        </button>
        <strong>{formatTempo(project.tempo)}</strong>
        <span className="dim">BPM</span>
        <button
          aria-label="テンポを上げる"
          onClick={() => {
            run(stepTempo(project, 1));
          }}
        >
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
      <button
        onClick={() => {
          runFile("new");
        }}
      >
        New
      </button>
      <button
        title="⌘O"
        onClick={() => {
          runFile("open");
        }}
      >
        Open
      </button>
      <button
        title="⌘S"
        onClick={() => {
          runFile("save");
        }}
      >
        Save
      </button>
      <button
        title="⇧⌘S"
        onClick={() => {
          runFile("save_as");
        }}
      >
        Save As
      </button>
      <div className="spacer" />
      <button
        onClick={() => {
          run(UNDO);
        }}
      >
        Undo
      </button>
      <button
        onClick={() => {
          run(REDO);
        }}
      >
        Redo
      </button>
      <button
        onClick={() => {
          run(addTrack(project));
        }}
      >
        + Track
      </button>
      <button
        onClick={() => {
          run(addScene(project));
        }}
      >
        + Scene
      </button>
    </header>
  );
}
