// 断られた理由の文での、値と範囲の書き方。名前・範囲・単位は、どれも生成された表 (src/parameters.ts) から読む。
import { CLIP_PARAMETERS, MIX_PARAMETERS } from "../../parameters";
import type { ClipParam, FoundNumber, FoundValue, MixParam, NotFinite, ParamId, Unit } from "../../types";
import { descriptor } from "../chain";
import { exact, unitText } from "../paramValue";

const NOT_FINITE: Readonly<Record<NotFinite, string>> = {
  NaN: "数ではない値",
  inf: "大きすぎる値",
  "-inf": "小さすぎる値",
};
const isNotFinite = (found: FoundValue): found is NotFinite => Object.hasOwn(NOT_FINITE, found);

const withUnit = (value: number, unit: string): string => (unit === "" ? `${value}` : `${value} ${unit}`);

/** すぐうしろに助詞が続く言葉。英数字で終わるなら、空ける。 */
export const spaced = (text: string): string => (/[\w%]$/u.test(text) ? `${text} ` : text);

/** 見つけた値。すぐうしろに助詞が続く。 */
export function foundText(found: FoundValue, unit = ""): string {
  if (isNotFinite(found)) return NOT_FINITE[found];
  return spaced(typeof found === "number" ? withUnit(exact(found), unit) : found);
}
/** 文の途中に入れる {@link foundText}。数の前を空ける。 */
export const midText = (found: FoundNumber, unit: string): string =>
  `${typeof found === "number" ? " " : ""}${foundText(found, unit)}`;
/** 割合 (0 から 1) を、% で。 */
export const shareText = (found: FoundNumber): string =>
  foundText(typeof found === "number" ? found * 100 : found, "%");

/** 「…にはできません」。 */
export const refusedValue = (found: string): string => `${found}にはできません`;

const between = (min: number, max: number, unit: Unit): string => `${min} から ${withUnit(max, unitText(unit))} `;

/** つまみの名前。 */
export const labelOf = (param: ParamId): string => `「${descriptor(param).label}」`;
export const unitOf = (param: ParamId): string => unitText(descriptor(param).unit);

/** 取れる値。 */
export function allowedText(param: ParamId): string {
  const { range, unit } = descriptor(param);
  if ("choices" in range) return `${range.choices.join("・")} `;
  return `${between(range.min, range.max, unit)}${range.off === null ? "" : "か「オフ」"}`;
}

const mixRange = (param: MixParam): string => {
  const { min, max, unit } = MIX_PARAMETERS[param];
  return between(min, max, unit);
};
/** 音量の範囲。チェーンの音量も同じ。 */
export const volumeRange = (): string => mixRange("volume_db");

/** ストリップの値 (`name` は、画面での名前) が、範囲の外。 */
export const mixText = (name: string, param: MixParam, found: FoundNumber): string =>
  `${name}は ${mixRange(param)}です。${refusedValue(foundText(found, unitText(MIX_PARAMETERS[param].unit)))}`;

export function clipParamText(param: ClipParam, found: FoundNumber): string {
  const { label, min, max, unit } = CLIP_PARAMETERS[param];
  return `「${label}」は ${between(min, max, unit)}です。${refusedValue(foundText(found, unitText(unit)))}`;
}

/** 長すぎる名前。`whose` は、だれのか (まだ無いものなら、空)。 */
export const longName = (whose: string, bytes: number): string =>
  `${whose}${whose === "" ? "" : "の"}名前が長すぎます。${bytes} バイトまでです (かなと漢字は 1 字 3 バイト)`;
