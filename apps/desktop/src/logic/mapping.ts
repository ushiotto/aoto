// MIDI の割り当ての一覧に出す言葉と、削除の操作。React にも Tauri にも依存しない。
import type { Mapping, MappingId, MapSource, MidiStatus, Project } from "../types";
import type { ScreenCommand } from "./action";
import { sameKnob, sentBy, wayOf, type WayShown } from "./mapControl";
import { mappables, pointing } from "./mapTargets";
import { targetText } from "./mapWords";
import { rangeOf, type RangeShown } from "./mappingRange";
import { noteName } from "./rollMath";

/** 出どころ (`ch1 CC74`、`ch10 C1`)。決まった入力だけなら、入力の名前 (分からなければ ID) も。 */
export function sourceLabel({ input, channel, control }: MapSource, status: MidiStatus | null): string {
  const { word, number } = sentBy(control);
  const what = word === "note" ? noteName(number) : `CC${number}`;
  const own = `ch${channel} ${what}`;
  if (input === null) return own;
  return `${own} · ${status?.ports.find(({ id }) => id === input)?.name ?? input}`;
}

/** 1 つのつまみが、両方を動かしうるか (同じ番号で、入力が同じか、片方が「どの入力でも」)。 */
function overlaps(a: MapSource, b: MapSource): boolean {
  if (a.channel !== b.channel) return false;
  if (a.input !== null && b.input !== null && a.input !== b.input) return false;
  return sameKnob(a.control, b.control);
}

/** 一覧の 1 行。 */
export interface MappingRow {
  id: MappingId;
  source: string;
  target: string;
  /** 先について、名前だけでは分からないこと ({@link SLOT_NOTE})。なければ null。 */
  note: string | null;
  /** つまみの送り方。操作の割り当てなら null。 */
  way: WayShown | null;
  /** 操作の割り当てなら null。 */
  range: RangeShown | null;
  /** 同じつまみが動かす、ほかの先の名前。 */
  shared: readonly string[];
  /** つまみの位置が、まだ画面の値に届いていない (通り過ぎるまで、値は動かない)。 */
  waiting: boolean;
}

/** クリップの割り当ては、クリップではなく、スロットに付く。 */
const SLOT_NOTE = "スロットの割り当てです。クリップを差し替えれば新しいクリップを鳴らし、空ならトラックを止めます";
const noteOf = ({ type }: Mapping["target"]): string | null => (type === "clip_launch" ? SLOT_NOTE : null);

/** いま待っている先について、名前だけでは分からないこと。なければ null。 */
export const learningNote = (status: MidiStatus | null): string | null =>
  status?.learning ? noteOf(status.learning) : null;

/** 送り方を選び間違えたときに、何が見えるか。選べる行が 1 つもなければ、出さない。 */
export const WAY_NOTE =
  "つまみを少し回しただけで値が大きく跳ぶか、逆に動くなら、送り方が違います。つまみの番号の横で選んでください";

/** 割り当ての一覧。 */
export function mappingRows(project: Project, status: MidiStatus | null): MappingRow[] {
  const mappings = project.mappings ?? [];
  const known = mappables(project);
  const nameOf = ({ target }: Mapping) => {
    const name = targetText(pointing(target));
    return known.get(name)?.label ?? name;
  };
  return mappings.map((mapping) => ({
    id: mapping.id,
    source: sourceLabel(mapping.source, status),
    target: nameOf(mapping),
    note: noteOf(mapping.target),
    way: mapping.range && wayOf(mapping.source.control),
    range: rangeOf(mapping),
    shared: mappings
      .filter((other) => other.id !== mapping.id && overlaps(other.source, mapping.source))
      .map((other) => nameOf(other)),
    waiting: status?.waiting.includes(mapping.id) === true,
  }));
}

/** いま待っている先の名前。待っていなければ null。 */
export function learningLabel(project: Project, status: MidiStatus | null): string | null {
  const learning = status?.learning ?? null;
  if (learning === null) return null;
  const name = targetText(pointing(learning));
  return mappables(project).get(name)?.label ?? name;
}

export const removeMapping = (mapping: MappingId): ScreenCommand => ({
  type: "mapping_remove",
  mapping: { id: mapping },
});
