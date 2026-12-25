import { useState, type KeyboardEvent } from "react";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { formatTrackNumber } from "../logic/trackCommands";
import { cancelsConfirm, removeTrack, renameKey, renameTrack, startsRename, type HeadMode } from "../logic/trackEdit";
import type { Track } from "../types";
import type { Action } from "../logic/action";

interface Props {
  track: Track;
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  run: (action: Action) => void;
}

/** トラックの見出し: 名前 (ダブルクリックか Enter で書き換え)、番号、消すボタン。 */
export function TrackHead({ track, number, run }: Props) {
  const [mode, setMode] = useState<HeadMode>("idle");
  const idle = () => {
    setMode("idle");
  };

  if (mode === "confirming_remove") {
    return (
      <RemoveConfirm
        name={track.name}
        onCancel={idle}
        onConfirm={() => {
          idle();
          run(removeTrack(track));
        }}
      />
    );
  }

  return (
    <div className="head">
      {mode === "renaming" ? (
        <NameInput
          name={track.name}
          onCancel={idle}
          onCommit={(typed) => {
            idle();
            const command = renameTrack(track, typed);
            if (command) run(command);
          }}
        />
      ) : (
        <button
          className="track-name fit"
          aria-label={`${track.name} の名前を変える`}
          title={`${track.name} — ダブルクリックか Enter で名前を変える`}
          onDoubleClick={() => {
            setMode("renaming");
          }}
          onKeyDown={(e) => {
            if (startsRename(e)) setMode("renaming");
          }}
        >
          {track.name}
        </button>
      )}
      <span className="dim">{formatTrackNumber(number)}</span>
      <button
        className="track-remove"
        aria-label={`${track.name} を消す`}
        title="トラックを消す"
        onClick={() => {
          setMode("confirming_remove");
        }}
      >
        ×
      </button>
    </div>
  );
}

interface NameInputProps {
  name: string;
  onCommit: (typed: string) => void;
  onCancel: () => void;
}

/** 名前の入力欄。Enter で確定、Escape か欄の外へ出るとやめる。 */
function NameInput({ name, onCommit, onCancel }: NameInputProps) {
  const ref = useFocusOnMount<HTMLInputElement>();
  return (
    <input
      ref={ref}
      className="track-name-input"
      aria-label={`${name} の新しい名前`}
      defaultValue={name}
      spellCheck={false}
      onBlur={onCancel}
      onKeyDown={(e) => {
        const action = renameKey(e.nativeEvent);
        if (action === "commit") onCommit(e.currentTarget.value);
        if (action === "cancel") onCancel();
      }}
    />
  );
}

interface RemoveConfirmProps {
  name: string;
  onConfirm: () => void;
  onCancel: () => void;
}

/** 消す前の確認。見出しの場所にそのまま出る。フォーカスは「No」に置く。 */
function RemoveConfirm({ name, onConfirm, onCancel }: RemoveConfirmProps) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const onKeyDown = (e: KeyboardEvent) => {
    if (cancelsConfirm(e)) onCancel();
  };
  return (
    <div className="head confirm" role="alertdialog" aria-label={`${name} を消しますか`}>
      <span>Remove?</span>
      <button
        className="confirm-choice"
        title="このトラックを消す (Undo で戻せる)"
        onClick={onConfirm}
        onKeyDown={onKeyDown}
      >
        Yes
      </button>
      <button ref={no} className="confirm-choice" title="消さない" onClick={onCancel} onKeyDown={onKeyDown}>
        No
      </button>
    </div>
  );
}
