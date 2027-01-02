// LFO の周を、トラックで 1 つ数えるか、ノート 1 つずつの頭から数えるか。DOM に依存しない。
import type { Lfo, LfoStart, Project } from "../types";
import type { ScreenCommand } from "./action";
import { descriptor } from "./chain";
import { pointAt } from "./host";
import { laneKey, valuesOf } from "./laneValues";
import type { KnobTarget } from "./laneScale";
import type { LfoAt } from "./lfo";
import type { LineHost } from "./lineHost";

export const START_NAMES: Readonly<Record<LfoStart, string>> = { track: "トラックで 1 つ", note: "ノートごと" };
export const STARTS: readonly LfoStart[] = ["track", "note"];

export const startOf = ({ start = "track" }: Pick<Lfo, "start">): LfoStart => start;
export const byNote = (lfo: Pick<Lfo, "start">): boolean => startOf(lfo) === "note";
export const setStart = ({ track, lfo }: LfoAt, start: LfoStart): ScreenCommand => ({
  type: "lfo_set_start",
  track: pointAt(track),
  lfo: { id: lfo },
  start,
});

/** ノート 1 つずつが、別々の値を聞けるか (Rust の `Automated::sways_with_notes` と同じ。答え合わせ: src/test/noteTargets.test.ts): 鳴っている音にも効く、音源の値だけ。 */
export function swaysWithNotes(target: KnobTarget): boolean {
  if (target.type !== "device_param") return false;
  const { device, automation } = descriptor(target.param);
  return device === "instrument" && automation === "linear";
}

/** いまの音源に、ノートごとに揺らせる値がないこと。あれば null。 */
export const noneByNote = (project: Project, track: LineHost): string | null =>
  valuesOf(project, track, (automation) => automation === "linear").some(({ options }) =>
    options.some(({ target, used }) => used && swaysWithNotes(target)),
  )
    ? null
    : "いまの音源には、ノートごとに揺らせる値がない";

/** `lfo` をノートごとに替えられない理由。もうノートごとなら、いつでもトラックに戻せるので null。 */
export function byNoteRefusal(project: Project, track: LineHost, lfo: Lfo): string | null {
  if (byNote(lfo)) return null;
  const stuck = lfo.targets.find(({ target }) => !swaysWithNotes(target));
  if (stuck === undefined) return noneByNote(project, track);
  const options = valuesOf(project, track, () => true).flatMap((group) => group.options);
  const name = options.find(({ key }) => key === laneKey(stuck.target))?.label ?? laneKey(stuck.target);
  return `${name} は、ノートごとには揺らせない (先から外すと、選べる)`;
}
