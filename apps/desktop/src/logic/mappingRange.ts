// MIDI の割り当ての、値の範囲: 見せ方と、打った範囲。React にも Tauri にも依存しない。
import { MIX_PARAMETERS } from "../parameters";
import type { Mapping, MappingId, Unit } from "../types";
import type { Intent } from "./action";
import { descriptor } from "./chain";
import { choicesOf } from "./devices";
import type { Texts } from "./draft";
import { exact, unitText } from "./paramValue";
import { fromPercent, percentEdit } from "./percent";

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

export function rangeOf({ target, range }: Mapping): RangeShown | null {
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

/** 欄の文字を、数として読む (読めなければ NaN)。書き換えていなければ、`now`。 */
function numberIn(text: string | undefined, now: number): number {
  if (text === undefined) return now;
  return text.trim() === "" ? Number.NaN : Number(text);
}

const asTyped = (value: number) => value;

/** 範囲の、書き換えた側だけを替える。数として読めないか、変わっていなければ null。書き換えていない側は、送る直前の値のまま。 */
export function typedRange(
  { id, range }: { id: MappingId; range: RangeShown | null },
  texts: Texts<"from" | "to">,
): Intent | null {
  if (range === null) return null;
  const [low, high] = [numberIn(texts.from, range.from), numberIn(texts.to, range.to)];
  if (!Number.isFinite(low) || !Number.isFinite(high)) return null;
  if (low === range.from && high === range.to) return null;
  return (project) => {
    const now = project.mappings?.find((mapping) => mapping.id === id)?.range;
    if (!now) return null;
    const read = range.percent ? fromPercent : asTyped;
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
