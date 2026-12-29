// MIDI の割り当ての一覧に出す言葉と、範囲・削除の操作。React にも Tauri にも依存しない。
import { MIX_PARAMETERS } from "../parameters";
import type { Mapping, MappingId, MapSource, MidiStatus, Project, Unit } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { descriptor } from "./chain";
import { choicesOf } from "./devices";
import type { Texts } from "./draft";
import { mappables, pointing } from "./mapTargets";
import { targetText } from "./mapWords";
import { exact, unitText } from "./paramValue";
import { fromPercent, percentEdit } from "./percent";
import { noteName } from "./rollMath";

/** 出どころ (`ch1 CC74`、`ch10 C1`)。決まった入力だけなら、入力の名前 (分からなければ ID) も。 */
export function sourceLabel({ input, channel, control }: MapSource, status: MidiStatus | null): string {
  const what = "cc" in control ? `CC${control.cc}` : noteName(control.note);
  const own = `ch${channel} ${what}`;
  if (input === null) return own;
  return `${own} · ${status?.ports.find(({ id }) => id === input)?.name ?? input}`;
}

/** 1 つのつまみが、両方を動かしうるか (同じ番号で、入力が同じか、片方が「どの入力でも」)。 */
function overlaps(a: MapSource, b: MapSource): boolean {
  if (a.channel !== b.channel) return false;
  if (a.input !== null && b.input !== null && a.input !== b.input) return false;
  if ("cc" in a.control) return "cc" in b.control && a.control.cc === b.control.cc;
  return "note" in b.control && a.control.note === b.control.note;
}

/** 値の範囲の欄。 */
export interface RangeShown {
  from: number;
  to: number;
  /** 値の単位 (なければ空)。 */
  unit: string;
  /** 値は割合で、% で見せて打つ (マクロの位置)。 */
  percent: boolean;
  /** 欄の説明。選ぶパラメータなら、番号の読み方。 */
  hint: string;
}

const unitOf = (target: Mapping["target"]): Unit =>
  target.type === "device_param"
    ? descriptor(target.param).unit
    : MIX_PARAMETERS[target.type === "track_mix" ? target.param : "volume_db"].unit;

function rangeOf({ target, range }: Mapping): RangeShown | null {
  if (range === null) return null;
  const choices = target.type === "device_param" ? choicesOf(target.param) : [];
  const percent = target.type === "macro";
  const shown = (value: number) => (percent ? Number(percentEdit(value)) : exact(value));
  return {
    from: shown(range.from),
    to: shown(range.to),
    unit: percent ? "%" : unitText(unitOf(target)),
    percent,
    hint:
      choices.length === 0
        ? "つまみの左端と右端の値。左のほうを大きくすると、逆向き"
        : `選ぶものの番号: ${choices.map((choice, at) => `${at + 1} ${choice}`).join("、")}`,
  };
}

/** 一覧の 1 行。 */
export interface MappingRow {
  id: MappingId;
  source: string;
  target: string;
  /** 操作の割り当てなら null。 */
  range: RangeShown | null;
  /** 同じつまみが動かす、ほかの先の名前。 */
  shared: readonly string[];
  /** つまみの位置が、まだ画面の値に届いていない (通り過ぎるまで、値は動かない)。 */
  waiting: boolean;
}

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

/** 欄の文字を、数として読む (読めなければ NaN)。書き換えていなければ、`now`。 */
function numberIn(text: string | undefined, now: number | undefined): number | undefined {
  if (text === undefined) return now;
  return text.trim() === "" ? Number.NaN : Number(text);
}

/** 範囲の、書き換えた側だけを替える。数として読めないか、変わっていなければ null。書き換えていない側は、送る直前の値のまま。 */
export function typedRange(
  { id, range }: Pick<MappingRow, "id" | "range">,
  texts: Texts<"from" | "to">,
): Intent | null {
  const [low, high] = [numberIn(texts.from, range?.from), numberIn(texts.to, range?.to)];
  if (!Number.isFinite(low) || !Number.isFinite(high)) return null;
  if (low === range?.from && high === range?.to) return null;
  return (project) => {
    const now = project.mappings?.find((mapping) => mapping.id === id)?.range;
    if (!now) return null;
    const read = (value: number) => (range?.percent === true ? fromPercent(value) : value);
    const from = texts.from === undefined ? now.from : read(low);
    const to = texts.to === undefined ? now.to : read(high);
    return { type: "mapping_set_range", mapping: { id }, from, to };
  };
}

/** 向きを逆にする (左端と右端の値を入れ替える)。 */
export const invertRange =
  (id: MappingId): Intent =>
  (project) => {
    const range = project.mappings?.find((mapping) => mapping.id === id)?.range;
    return range ? { type: "mapping_set_range", mapping: { id }, from: range.to, to: range.from } : null;
  };
