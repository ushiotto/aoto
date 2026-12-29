import type { RefObject } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { TrackWork } from "../hooks/useTrackWork";
import type { Action } from "../logic/action";
import { keyArea } from "../logic/keyFocus";
import { formatTrackNumber } from "../logic/trackCommands";
import { renameTrack } from "../logic/trackEdit";
import type { Track } from "../types";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  root: RefObject<HTMLDivElement | null>;
  track: Track;
  number: number;
  work: TrackWork;
  run: (action: Action) => void;
  /** 名前を書き換え中か。 */
  renaming: boolean;
  setRenaming: (renaming: boolean) => void;
  /** 書き換えを、自分で終えた。フォーカスは、名前に戻る。 */
  end: () => void;
  ask: () => void;
}

/**
 * 消してよいか尋ねていないときの、トラックの見出し: 名前 (ダブルクリックか Enter / F2 で書き換え、ドラッグで並べ替え)、番号、消すボタン。
 * キーは、引き受ける操作を宣言するだけ (どのキーかは src/logic/keymap.ts が決める)。中のどこにフォーカスがあっても、このトラックに効く。
 */
export function TrackFace({ root, track, number, work, run, renaming, setRenaming, end, ask }: Props) {
  const rename = () => {
    setRenaming(true);
  };
  // 名前の上で「書き換えを始める」(Enter / F2) を引き受ける。
  const name = useKeyTarget({ edit: rename }, { active: !renaming });
  const head = useKeyTarget({ ...work.keysOf(track.id), remove: ask }, { active: !renaming });
  return (
    <div ref={root} className={`head ${track.role}`} {...keyArea("track")} {...head}>
      {renaming ? (
        <EditInput
          className="track-name-input"
          label={`${track.name} の新しい名前`}
          text={track.name}
          onLeave={() => {
            setRenaming(false);
          }}
          onCancel={end}
          onCommit={(typed) => {
            end();
            const command = renameTrack(track, typed);
            if (command) run(command);
          }}
        />
      ) : (
        <OpButton
          operation="track_rename"
          className="track-name fit"
          aria-label={`${track.name} の名前を変える`}
          title={`${track.name} — ダブルクリックか Enter で名前を変える、ドラッグで並べ替える`}
          onDoubleClick={rename}
          onPointerDown={(e) => {
            work.begin(e, track.id);
          }}
          {...work.handlers}
          {...name}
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
        onClick={ask}
      >
        ×
      </OpButton>
    </div>
  );
}
