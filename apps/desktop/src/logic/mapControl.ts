// MIDI の出どころの、つまみの送り方 (crates/aoto-core/src/mapping/source.rs)。DOM に依存しない。
import type { MapControl, MappingId } from "../types";
import type { Intent } from "./action";

/** 送り方と番号。 */
export interface Sent {
  /** CLI での書き方。 */
  word: "cc" | "note" | "cc14" | "cc-twos" | "cc-sign" | "cc-offset";
  number: number;
}

export function sentBy(control: MapControl): Sent {
  if ("cc" in control) return { word: "cc", number: control.cc };
  if ("note" in control) return { word: "note", number: control.note };
  if ("cc14" in control) return { word: "cc14", number: control.cc14 };
  if ("cc_twos" in control) return { word: "cc-twos", number: control.cc_twos };
  if ("cc_sign" in control) return { word: "cc-sign", number: control.cc_sign };
  return { word: "cc-offset", number: control.cc_offset };
}

/** 値を動かすつまみの、送り方。 */
export type Way = Exclude<Sent["word"], "note">;

/** 一覧での名前。相対の 2 つの数は、1 つ進めたときと、1 つ戻したときに届くもの。 */
const WAY_NAMES = {
  cc: "位置",
  cc14: "位置 14 ビット",
  "cc-twos": "相対 1 / 127",
  "cc-sign": "相対 1 / 65",
  "cc-offset": "相対 65 / 63",
} as const satisfies Record<Way, string>;

/** 14 ビットの下の 7 ビットは、上の番号に、これを足した番号で届く。 */
const LOWER_HALF = 32;

/** 割り当ての値の送り方の欄。 */
export interface WayShown {
  way: Way;
  /** 選べる送り方と、その名前。14 ビットは、上の番号になれるもの (0 から 31) だけ。 */
  choices: readonly (readonly [Way, string])[];
}

const WAYS = ["cc", "cc14", "cc-twos", "cc-sign", "cc-offset"] as const satisfies readonly Way[];

/** `control` の送り方と、選べるもの。ノートなら null。 */
export function wayOf(control: MapControl): WayShown | null {
  const { word, number } = sentBy(control);
  if (word === "note") return null;
  const open = WAYS.filter((way) => way !== "cc14" || number < LOWER_HALF);
  return { way: word, choices: open.map((way) => [way, WAY_NAMES[way]] as const) };
}

const CONTROL_BY = {
  cc: (cc) => ({ cc }),
  cc14: (cc14) => ({ cc14 }),
  "cc-twos": (cc_twos) => ({ cc_twos }),
  "cc-sign": (cc_sign) => ({ cc_sign }),
  "cc-offset": (cc_offset) => ({ cc_offset }),
} as const satisfies Record<Way, (number: number) => MapControl>;

/** 送り方だけを替える。入力・チャンネル・番号は、送る直前のまま。選べない名前か、変わらなければ null。 */
export const setWay =
  (id: MappingId, name: string): Intent =>
  (project) => {
    const source = project.mappings?.find((mapping) => mapping.id === id)?.source;
    const shown = source && wayOf(source.control);
    const way = shown?.choices.find(([own]) => own === name)?.[0];
    if (!source || !way || way === shown.way) return null;
    const control = CONTROL_BY[way](sentBy(source.control).number);
    return { type: "mapping_set_source", mapping: { id }, source: { ...source, control } };
  };

/** 届く番号。 */
const numbersOf = ({ word, number }: Sent): readonly number[] =>
  word === "cc14" ? [number, number + LOWER_HALF] : [number];

/** 同じつまみの動きが、両方に当たりうるか。14 ビットどうしは、上の番号だけで決まる (下の番号どうしが重なるのは、上が同じとき)。 */
export function sameKnob(a: MapControl, b: MapControl): boolean {
  const [one, other] = [sentBy(a), sentBy(b)];
  if ((one.word === "note") !== (other.word === "note")) return false;
  return numbersOf(one).some((number) => numbersOf(other).includes(number));
}
