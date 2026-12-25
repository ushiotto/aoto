import { useState } from "react";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { formatTrackNumber } from "../logic/trackCommands";
import { removeAsk, removeTrack, renameTrack, type HeadMode } from "../logic/trackEdit";
import type { Track } from "../types";
import type { Action } from "../logic/action";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  /** このトラックを消すと一緒に消える、グループの中身の数。 */
  members: number;
  run: (action: Action) => void;
}

/**
 * トラックの見出し: 名前 (ダブルクリックか Enter / F2 で書き換え)、番号、消すボタン。
 * キーは、引き受ける操作を宣言するだけ (どのキーかは src/logic/keymap.ts が決める)。
 */
export function TrackHead({ track, number, members, run }: Props) {
  const [mode, setMode] = useState<HeadMode>("idle");
  const idle = () => {
    setMode("idle");
  };
  // 名前の上で「書き換えを始める」(Enter / F2) を引き受ける。
  const nameTarget = useKeyTarget(
    {
      edit: () => {
        setMode("renaming");
      },
    },
    { active: mode === "idle" },
  );

  if (mode === "confirming_remove") {
    return (
      <RemoveConfirm
        name={track.name}
        members={members}
        onCancel={idle}
        onConfirm={() => {
          idle();
          run(removeTrack(track));
        }}
      />
    );
  }

  return (
    <div className={`head ${track.role}`}>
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
        <OpButton
          operation="track_rename"
          className="track-name fit"
          aria-label={`${track.name} の名前を変える`}
          title={`${track.name} — ダブルクリックか Enter で名前を変える`}
          onDoubleClick={() => {
            setMode("renaming");
          }}
          {...nameTarget}
        >
          {track.name}
        </OpButton>
      )}
      <span className="dim">{formatTrackNumber(number)}</span>
      <OpButton
        operation="track_remove"
        className="track-remove"
        aria-label={`${track.name} を消す`}
        title="トラックを消す"
        onClick={() => {
          setMode("confirming_remove");
        }}
      >
        ×
      </OpButton>
    </div>
  );
}

interface NameInputProps {
  name: string;
  onCommit: (typed: string) => void;
  onCancel: () => void;
}

/** 名前の入力欄。「確定する」(Enter) と「やめる」(Escape) を引き受ける。欄の外へ出ても、やめる。 */
function NameInput({ name, onCommit, onCancel }: NameInputProps) {
  const ref = useFocusOnMount<HTMLInputElement>();
  const target = useKeyTarget({
    commit: () => {
      if (ref.current !== null) onCommit(ref.current.value);
    },
    cancel: onCancel,
  });
  return (
    <input
      ref={ref}
      className="track-name-input"
      aria-label={`${name} の新しい名前`}
      defaultValue={name}
      spellCheck={false}
      onBlur={onCancel}
      {...target}
    />
  );
}

interface RemoveConfirmProps {
  name: string;
  members: number;
  onConfirm: () => void;
  onCancel: () => void;
}

/** 消す前の確認。グループなら、中身が何本一緒に消えるかも言う。見出しの場所にそのまま出る。フォーカスは「No」に置く。「やめる」(Escape) を引き受ける。 */
function RemoveConfirm({ name, members, onConfirm, onCancel }: RemoveConfirmProps) {
  const no = useFocusOnMount<HTMLButtonElement>();
  const target = useKeyTarget({ cancel: onCancel });
  const { text, label, title } = removeAsk(name, members);
  return (
    <div className="head confirm" role="alertdialog" aria-label={label} {...target}>
      <span>{text}</span>
      <OpButton operation="track_remove" className="confirm-choice" title={title} onClick={onConfirm}>
        Yes
      </OpButton>
      <OpButton operation="cancel" ref={no} className="confirm-choice" title="消さない (Esc)" onClick={onCancel}>
        No
      </OpButton>
    </div>
  );
}
