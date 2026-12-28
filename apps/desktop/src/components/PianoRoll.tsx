import { useState } from "react";
import type { Session } from "../hooks/useSession";
import { isNoteClip, notesOf, soundClipIn } from "../logic/clips";
import { keyArea } from "../logic/keyFocus";
import { initialLowest, shiftOctave } from "../logic/rollMath";
import { openClip, openContent, openEmpty, type Slot } from "../logic/slots";
import type { View } from "../types";
import { AudioClipFace } from "./AudioClipFace";
import { ClipEditor } from "./ClipEditor";
import { EmptySlot } from "./EmptySlot";

interface Props extends Pick<Session, "run" | "assets" | "takes" | "grasp"> {
  view: View;
  /** 出しているのは前の中身で、新しい中身を待っている。 */
  busy: boolean;
  /** 開いているクリップを読めない理由。 */
  unopened: string | null;
  selected: Slot | null;
}

const HINT = "クリップをクリックすると開きます。空のスロットは、止まっているときにダブルクリックで作れます。";

/** 選択中のクリップの中身の欄 (ノートなら編集し、オーディオなら音声ファイルを見せる)。クリップを開いていなければ案内を出す。 */
export function PianoRoll({ view, busy, unopened, selected, assets, takes, grasp, run }: Props) {
  // 表示範囲はクリップを開いたときに一度だけ決める。ノートを足すたびに動くと狙いがずれる。
  const [range, setRange] = useState({ key: "", lowest: 36 });
  // 見せているエンベロープの先。クリップを替えても、同じ先がそのトラックにあれば、続けて見せる。
  const [shown, show] = useState<string | null>(null);
  const lanes = { shown, show };
  // 選んだスロットは ID で持つ。トラック・シーン・クリップがなくなっていたら (CLI が消した)、開いていない扱いにする。
  // 中身は、画面で 1 つだけが持っている (src/logic/openClip.ts)。届くまでは、前のクリップの絵も見せず、空のままにする。
  const open = openContent(view.project, selected);
  const key = open ? `${open.track.id}:${open.clip.id}` : "";
  if (open && range.key !== key) {
    setRange({ key, lowest: initialLowest(notesOf(open.clip).map((n) => n.pitch)) });
  }

  const empty = openEmpty(view.project, selected);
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
  // 届いた中身の欄と、キーの効く場所を同じにする: フォーカスは、消えた欄からここを通って、届いた欄へ移る。
  if (coming)
    return (
      <section className="roll" tabIndex={-1} aria-busy {...keyArea(isNoteClip(coming.clip) ? "roll" : "clip")}>
        {unopened !== null && (
          <output className="roll-empty dim" title={unopened}>
            {`クリップの中身を読めません。読み直しています: ${unopened}`}
          </output>
        )}
      </section>
    );
  if (!open) {
    return (
      <div className="roll">
        <div className="roll-empty dim" title={HINT}>
          {HINT}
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
      lowest={range.lowest}
      onShiftOctave={(octaves) => {
        setRange((v) => ({ ...v, lowest: shiftOctave(v.lowest, octaves) }));
      }}
      run={run}
    />
  );
}
