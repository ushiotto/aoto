import { useHeadMode } from "../hooks/useHeadMode";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { keyOf } from "../logic/routing";
import { formatTrackNumber } from "../logic/trackCommands";
import { removeAsk, removeTrack, renameTrack } from "../logic/trackEdit";
import type { Track } from "../types";
import type { Action } from "../logic/action";
import { OpButton } from "./OpButton";
import { RemoveConfirm } from "./RemoveConfirm";
import { EditInput } from "./TextFields";

interface Props {
  track: Track;
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  /** このトラックを消すと一緒に消える、グループの中身。 */
  inside: readonly Track[];
  run: (action: Action) => void;
}

/**
 * トラックの見出し: 名前 (ダブルクリックか Enter / F2 で書き換え)、番号、消すボタン。
 * キーは、引き受ける操作を宣言するだけ (どのキーかは src/logic/keymap.ts が決める)。
 */
export function TrackHead({ track, number, inside, run }: Props) {
  const members = keyOf(inside);
  const { root, mode, setMode, end } = useHeadMode(members);
  // 名前の上で「書き換えを始める」(Enter / F2) を引き受ける。
  const nameTarget = useKeyTarget(
    {
      edit: () => {
        setMode("renaming");
      },
    },
    { active: mode === "idle" },
  );

  if (typeof mode === "object") {
    return (
      <RemoveConfirm
        // 中身が変わったら、尋ね直す: フォーカスも「No」から始める。
        key={`${mode.members} ${mode.again}`}
        operation="track_remove"
        ask={removeAsk(
          track.name,
          inside.map(({ name }) => name),
          mode.again,
        )}
        onCancel={() => {
          end(".track-remove");
        }}
        onConfirm={() => {
          end(".track-remove");
          run(
            removeTrack(track, () => {
              setMode({ members: null, again: true });
            }),
          );
        }}
      />
    );
  }

  return (
    <div ref={root} className={`head ${track.role}`}>
      {mode === "renaming" ? (
        <EditInput
          className="track-name-input"
          label={`${track.name} の新しい名前`}
          text={track.name}
          onLeave={() => {
            setMode("idle");
          }}
          onCancel={() => {
            end(".track-name");
          }}
          onCommit={(typed) => {
            end(".track-name");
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
          setMode({ members, again: false });
        }}
      >
        ×
      </OpButton>
    </div>
  );
}
