// MIDI ファイルのトラックを置く、空のスロットの選び方。DOM に依存しない。
import { clipsOf, takesNotes } from "./clips";
import { plain } from "./plainText";
import { chosenSlot, openBlank, slotAt, slotsOf, type Chosen, type Slot } from "./slots";
import type { Project, SceneId, Track, TrackId } from "../types";

/** ノートを置ける、空のスロットのあるシーン (上から)。 */
const blanksIn = (project: Project, track: Track): SceneId[] =>
  takesNotes(track)
    ? slotsOf(track, project.scenes)
        .filter(({ clip }) => clip === null)
        .map(({ scene }) => scene.id)
    : [];

/** はじめに置こうとするスロット: 選んでいるスロットが空ならそこ。なければ、選んでいるトラックから順に、いちばん上の空のスロット。どこにもなければ null。 */
export function firstBlank(project: Project, selected: Chosen | null): Slot | null {
  const at = chosenSlot(selected);
  if (at !== null && openBlank(project, at) !== null) return at;
  const own = project.tracks.filter(({ id }) => id === selected?.track);
  for (const track of [...own, ...project.tracks]) {
    const [scene] = blanksIn(project, track);
    if (scene !== undefined) return { track: track.id, scene };
  }
  return null;
}

/** 空のスロットがどこにもないわけ。 */
const NO_BLANK = "ノートを置ける空のスロットがありません。シーンかトラックを足すと、置けます";

/** {@link firstBlank} が無いときに言うこと。分からないスロットがあれば、どこにも無いとは言えない。 */
export const noBlank = ({ tracks }: Project): string =>
  tracks.some((track) => clipsOf(track) === null) ? "スロットを、まだ読んでいます" : NO_BLANK;

export interface AimOption {
  value: string;
  label: string;
}

/** 選べるトラックとシーン: 空のスロットのあるもの。いまの行き先は、埋まっていても並べる (なぜ置けないかを見せるため)。 */
export function aimOptions(project: Project, at: Slot): { tracks: AimOption[]; scenes: AimOption[] } {
  const track = slotAt(project, at)?.track;
  const blanks = track === undefined ? [] : blanksIn(project, track);
  return {
    tracks: project.tracks
      .filter((one) => one.id === at.track || blanksIn(project, one).length > 0)
      .map(({ id, name }) => ({ value: String(id), label: plain(name) })),
    scenes: project.scenes.flatMap(({ id, name }, index) =>
      id === at.scene || blanks.includes(id)
        ? [{ value: String(id), label: `${String(index + 1)} ${plain(name)}`.trimEnd() }]
        : [],
    ),
  };
}

/** トラック `id` に替える。いまのシーンが空ならそのまま、埋まっていれば、いちばん上の空のスロット。 */
export function aimedTrack(project: Project, at: Slot, id: TrackId): Slot {
  const track = project.tracks.find((one) => one.id === id);
  const blanks = track === undefined ? [] : blanksIn(project, track);
  const scene = blanks.includes(at.scene) ? at.scene : blanks[0];
  return scene === undefined ? at : { track: id, scene };
}
