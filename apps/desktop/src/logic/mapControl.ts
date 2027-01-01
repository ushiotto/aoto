// MIDI の出どころの、つまみの送り方 (crates/aoto-core/src/mapping/source.rs)。DOM に依存しない。
import type { MapControl } from "../types";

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

/** 一覧で、番号のうしろに付ける言葉。ふつうの CC とノートには付けない。 */
export const WAY_WORDS = {
  cc: "",
  note: "",
  cc14: " 14 ビット",
  "cc-twos": " 相対 (2 の補数)",
  "cc-sign": " 相対 (符号と大きさ)",
  "cc-offset": " 相対 (64 からの差)",
} as const satisfies Record<Sent["word"], string>;

/** 14 ビットの下の 7 ビットは、上の番号に、これを足した番号で届く。 */
const LOWER_HALF = 32;

/** 届く番号。 */
const numbersOf = ({ word, number }: Sent): readonly number[] =>
  word === "cc14" ? [number, number + LOWER_HALF] : [number];

/** 同じつまみの動きが、両方に当たりうるか。14 ビットどうしは、上の番号だけで決まる (下の番号どうしが重なるのは、上が同じとき)。 */
export function sameKnob(a: MapControl, b: MapControl): boolean {
  const [one, other] = [sentBy(a), sentBy(b)];
  if ((one.word === "note") !== (other.word === "note")) return false;
  return numbersOf(one).some((number) => numbersOf(other).includes(number));
}
