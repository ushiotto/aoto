import { useHeadMode } from "../hooks/useHeadMode";
import type { TrackWork } from "../hooks/useTrackWork";
import type { Action } from "../logic/action";
import { keyOf } from "../logic/routing";
import { removeAsk, removeTrack } from "../logic/trackEdit";
import type { Track } from "../types";
import { RemoveConfirm } from "./RemoveConfirm";
import { TrackFace } from "./TrackFace";

interface Props {
  track: Track;
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  /** このトラックを消すと一緒に消える、グループの中身。 */
  inside: readonly Track[];
  work: TrackWork;
  run: (action: Action) => void;
}

/** トラックの見出し。消してよいか尋ねているあいだは、その問い。 */
export function TrackHead({ track, number, inside, work, run }: Props) {
  const members = keyOf(inside);
  const { root, mode, setMode, end } = useHeadMode(members);
  if (typeof mode !== "object") {
    return (
      <TrackFace
        root={root}
        track={track}
        number={number}
        work={work}
        run={run}
        renaming={mode === "renaming"}
        setRenaming={(renaming) => {
          setMode(renaming ? "renaming" : "idle");
        }}
        end={() => {
          end(".track-name");
        }}
        ask={() => {
          setMode({ members, again: false });
        }}
      />
    );
  }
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
