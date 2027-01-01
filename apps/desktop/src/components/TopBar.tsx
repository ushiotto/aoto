import type { FileAction } from "../logic/fileRequests";
import { addAudioTrack, addScene, addTrack, REDO, UNDO } from "../logic/trackCommands";
import type { View } from "../types";
import type { Action } from "../logic/action";
import { AddButton } from "./AddButton";
import { BarButton } from "./BarButton";
import { OpenFile } from "./OpenFile";
import { PageButtons } from "./PageButtons";
import { Tempo } from "./Tempo";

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
  return (
    <header className="bar">
      <h1>aoto</h1>
      <PageButtons song={song} show={showSong} />
      <Tempo view={view} run={run} />
      <OpenFile view={view} />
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
