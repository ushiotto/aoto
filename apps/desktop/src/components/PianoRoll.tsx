import { useState } from "react";
import { useHeir } from "../hooks/useHeir";
import type { Session } from "../hooks/useSession";
import { isNoteClip, notesOf, soundClipIn } from "../logic/clips";
import { initialLowest, shiftOctave } from "../logic/rollMath";
import { openClip, openEmpty, type Slot } from "../logic/slots";
import type { View } from "../types";
import { AudioClipFace } from "./AudioClipFace";
import { ClipEditor } from "./ClipEditor";
import { EmptySlot } from "./EmptySlot";

interface Props extends Pick<Session, "run" | "assets" | "grasp"> {
  view: View;
  selected: Slot | null;
}

const HINT =
  "クリップをクリックするとここでノートを編集できます。何も鳴っていないトラックの空のスロットをダブルクリックすると、新しいクリップができます。";

/** 選択中のクリップの中身の欄。中身が替わっても、欄にあったフォーカスは、欄かマス目に残る。 */
export function PianoRoll(props: Props) {
  const { project } = props.view;
  const open = openClip(project, props.selected);
  const empty = openEmpty(project, props.selected);
  const heir = useHeir(`${open?.clip.id ?? ""}:${empty ? `${empty.track.id}:${empty.slot.scene.id}` : ""}`);
  return (
    <div className="roll-place" {...heir}>
      <Contents {...props} />
    </div>
  );
}

/** ノートのクリップなら編集し、オーディオなら音声ファイルを見せる。クリップを開いていなければ案内を出す。 */
function Contents({ view, selected, assets, grasp, run }: Props) {
  // 表示範囲はクリップを開いたときに一度だけ決める。ノートを足すたびに動くと狙いがずれる。
  const [range, setRange] = useState({ key: "", lowest: 36 });
  // 選んだスロットは ID で持つ。トラック・シーン・クリップがなくなっていたら (CLI が消した)、開いていない扱いにする。
  const open = openClip(view.project, selected);
  const key = open ? `${open.track.id}:${open.clip.id}` : "";
  if (open && range.key !== key) {
    setRange({ key, lowest: initialLowest(notesOf(open.clip).map((n) => n.pitch)) });
  }

  const empty = openEmpty(view.project, selected);
  if (empty) {
    const { track, slot } = empty;
    return (
      <EmptySlot key={`${track.id}:${slot.scene.id}`} view={view} track={track} slot={slot} assets={assets} run={run} />
    );
  }

  if (!open) {
    return (
      <section className="roll">
        <div className="roll-empty dim" title={HINT}>
          {HINT}
        </div>
      </section>
    );
  }

  const { track, clip } = open;
  if (!isNoteClip(clip)) {
    const sound = soundClipIn(view.project, clip.id);
    // クリップの指すアセットは、いつもある (アプリが守る)。
    return sound && <AudioClipFace key={key} view={view} {...sound} assets={assets} grasp={grasp} run={run} />;
  }
  return (
    <ClipEditor
      key={key}
      view={view}
      track={track}
      clip={clip}
      lowest={range.lowest}
      onShiftOctave={(octaves) => {
        setRange((v) => ({ ...v, lowest: shiftOctave(v.lowest, octaves) }));
      }}
      run={run}
    />
  );
}
