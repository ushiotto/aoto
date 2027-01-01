import { useKeyNames } from "../hooks/useKeys";
import { fileName } from "../logic/cli";
import type { OperationId } from "../logic/keymap";
import type { FileAction } from "../logic/fileRequests";
import { addAudioTrack, addScene, addTrack, tempoText, REDO, stepTempo, UNDO } from "../logic/trackCommands";
import type { View } from "../types";
import type { Action } from "../logic/action";
import { AddButton } from "./AddButton";
import { OpButton } from "./OpButton";
import { PageButtons } from "./PageButtons";

interface Props {
  view: View;
  run: (action: Action) => void;
  runFile: (action: FileAction) => void;
  /** 曲の画面を開いているかと、切り替え。 */
  song: boolean;
  showSong: (open: boolean) => void;
}

/**
 * 上の帯: 画面の切り替え、テンポ、開いているファイル、新規・開く・保存、Undo/Redo、トラックとシーンの追加。
 * ツールチップ (操作の名前とキー) は、キーの登録簿 (src/logic/keymap.ts) から作る。
 */
export function TopBar({ view, run, runFile, song, showSong }: Props) {
  const { tooltipOf } = useKeyNames();
  const { project } = view;
  return (
    <header className="bar">
      <h1>aoto</h1>
      <PageButtons song={song} show={showSong} />
      <div className="tempo">
        <OpButton
          operation="tempo_down"
          aria-label="テンポを下げる"
          title={tooltipOf("tempo_down")}
          onClick={() => {
            run(stepTempo(-1));
          }}
        >
          −
        </OpButton>
        <strong>{tempoText(project)}</strong>
        <span className="dim">BPM</span>
        <OpButton
          operation="tempo_up"
          aria-label="テンポを上げる"
          title={tooltipOf("tempo_up")}
          onClick={() => {
            run(stepTempo(1));
          }}
        >
          ＋
        </OpButton>
      </div>
      <div className="file" title={view.path ?? "まだ保存していないプロジェクト"}>
        <strong className="fit">{view.path === null ? "未保存" : fileName(view.path)}</strong>
        {view.dirty && (
          <span className="unsaved" aria-label="保存していない変更があります">
            ●
          </span>
        )}
      </div>
      <BarButton
        id="new"
        label="New"
        onPress={() => {
          runFile("new");
        }}
      />
      <BarButton
        id="open"
        label="Open"
        onPress={() => {
          runFile("open");
        }}
      />
      <BarButton
        id="save"
        label="Save"
        onPress={() => {
          runFile("save");
        }}
      />
      <BarButton
        id="save_as"
        label="Save As"
        onPress={() => {
          runFile("save_as");
        }}
      />
      <div className="spacer" />
      <BarButton
        id="undo"
        label="Undo"
        onPress={() => {
          run(UNDO);
        }}
      />
      <BarButton
        id="redo"
        label="Redo"
        onPress={() => {
          run(REDO);
        }}
      />
      <AddButton view={view} operation="track_add" kind="track" label="+ Track" add={addTrack} run={run} />
      <AddButton view={view} operation="audio_track_add" kind="audio" label="+ Audio" add={addAudioTrack} run={run} />
      <BarButton
        id="scene_add"
        label="+ Scene"
        onPress={() => {
          run(addScene);
        }}
      />
    </header>
  );
}

interface BarButtonProps {
  /** 操作の名前 (src/logic/keymap.ts の id)。ツールチップ (操作の名前とキー) は、そこから作る。 */
  id: OperationId;
  label: string;
  onPress: () => void;
}

function BarButton({ id, label, onPress }: BarButtonProps) {
  const { tooltipOf } = useKeyNames();
  return (
    <OpButton operation={id} title={tooltipOf(id)} onClick={onPress}>
      {label}
    </OpButton>
  );
}
