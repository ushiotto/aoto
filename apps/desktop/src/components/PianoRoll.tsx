import { useState } from "react";
import { useOpened } from "../hooks/useOpened";
import type { Session } from "../hooks/useSession";
import { isNoteClip, soundClipIn } from "../logic/clips";
import { chosenSlot, openClip, openContent, openEmpty, type Chosen } from "../logic/slots";
import type { View } from "../types";
import { AudioClipFace } from "./AudioClipFace";
import { ClipEditor } from "./ClipEditor";
import { ComingClip } from "./ComingClip";
import { EmptySlot } from "./EmptySlot";

interface Props extends Pick<Session, "run" | "assets" | "takes" | "grasp"> {
  view: View;
  /** 出しているのは前の中身で、新しい中身を待っている。 */
  busy: boolean;
  /** 開いているクリップを読めない理由。 */
  unopened: string | null;
  selected: Chosen | null;
  /** 上に開いている画面 (案内の文が違う)。 */
  page?: keyof typeof HINTS;
}

const HINTS = {
  session: "クリップをクリックすると開きます。空のスロットは、止まっているときにダブルクリックで作れます。",
  song: "クリップの中身は、Session の画面でクリップを選ぶと開きます。",
};

/** 選択中のクリップの中身の欄 (ノートなら編集し、オーディオなら音声ファイルを見せる)。クリップを開いていなければ案内を出す。 */
export function PianoRoll({ view, busy, unopened, selected, assets, takes, page = "session", grasp, run }: Props) {
  // 見せているエンベロープの先。クリップを替えても、同じ先がそのトラックにあれば、続けて見せる。
  const [shown, show] = useState<string | null>(null);
  const lanes = { shown, show };
  // 選んだスロットは ID で持つ。トラック・シーン・クリップがなくなっていたら (CLI が消した)、開いていない扱いにする。
  // 中身は、画面で 1 つだけが持っている (src/logic/openClip.ts)。届くまでは、前のクリップの絵も見せず、空のままにする。
  const open = openContent(view.project, selected);
  const { key, lowest, shiftOctaves, quantize } = useOpened(chosenSlot(selected), open);

  const empty = openEmpty(view.project, chosenSlot(selected));
  if (empty) {
    const { track, slot } = empty;
    return (
      <EmptySlot
        key={`${track.id}:${slot.scene.id}`}
        view={view}
        track={track}
        slot={slot}
        assets={assets}
        takes={takes}
        run={run}
      />
    );
  }

  const coming = open ? null : openClip(view.project, selected);
  if (coming) return <ComingClip clip={coming.clip} unopened={unopened} />;
  if (!open) {
    return (
      <div className="roll">
        <div className="roll-empty dim" title={HINTS[page]}>
          {HINTS[page]}
        </div>
      </div>
    );
  }

  const { track, clip } = open;
  if (!isNoteClip(clip)) {
    const sound = soundClipIn(view.project, clip.id);
    // クリップの指すアセットは、いつもある (アプリが守る)。
    return (
      sound && (
        <AudioClipFace
          key={key}
          busy={busy}
          view={view}
          {...sound}
          assets={assets}
          grasp={grasp}
          lanes={lanes}
          run={run}
        />
      )
    );
  }
  return (
    <ClipEditor
      key={key}
      busy={busy}
      view={view}
      track={track}
      clip={clip}
      lanes={lanes}
      lowest={lowest}
      quantize={quantize}
      onShiftOctave={shiftOctaves}
      run={run}
    />
  );
}
