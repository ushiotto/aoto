// マクロの線が、いま何を動かすか: クリップ 1 つか曲の中では、先に自分の線があれば、それが勝つ。決まりは Rust の `aoto_core::opened` (driven.test.ts と
// rackEdits.test.ts が突き合わせる)。DOM に依存しない。
import { LIMITS } from "../parameters";
import type { Envelope, MacroId, MacroTarget, Rack } from "../types";
import type { ChainHost } from "./host";
import type { KnobTarget, LaneTarget } from "./laneScale";
import { laneKey } from "./laneValues";
import { macrosOf, paramText } from "./macros";

type Lines = readonly Pick<Envelope, "target">[];
type Racks = readonly Rack[] | undefined;

/** マクロの先を、線の先の形で。 */
const placeOf = ({ device, param }: MacroTarget): KnobTarget => ({ type: "device_param", device, param });

/** `racks` のマクロ `id` が回す先。 */
const targetsOf = (racks: Racks = [], id: MacroId): readonly MacroTarget[] =>
  racks.flatMap((rack) => macrosOf(rack)).find((macro) => macro.id === id)?.targets ?? [];

/** {@link targetsOf} を、線の先の形で。 */
export const placesOf = (racks: Racks, id: MacroId): readonly KnobTarget[] =>
  targetsOf(racks, id).map((one) => placeOf(one));

/** 線 1 本が動かす先 1 つ。`line` は、`lines` のどれか。 */
export interface Aim<L> {
  target: KnobTarget;
  line: L;
  /** マクロの線から開いたなら、そのマクロ。 */
  macro: MacroId | null;
}

/** `lines` (クリップ 1 つか、曲のもの) が動かす先のすべて。 */
export function aimsOf<L extends { target: LaneTarget }>(racks: Racks, lines: readonly L[]): readonly Aim<L>[] {
  const own = new Set(lines.map(({ target }) => laneKey(target)));
  return lines.flatMap((line): Aim<L>[] => {
    const { target } = line;
    if (target.type !== "macro") return [{ target, line, macro: null }];
    return placesOf(racks, target.macro)
      .filter((one) => !own.has(laneKey(one)))
      .map((one) => ({ target: one, line, macro: target.macro }));
  });
}

/** `lines` にマクロ `id` の線があるのに、自分の線のほうが先なので、それでは動かない先。 */
export function beatenIn(racks: Racks, lines: Lines, id: MacroId): readonly MacroTarget[] {
  const own = new Set(lines.map(({ target }) => laneKey(target)));
  return own.has(laneKey({ type: "macro", macro: id }))
    ? targetsOf(racks, id).filter((one) => own.has(laneKey(placeOf(one))))
    : [];
}

/** {@link beatenIn} の文。なければ null。狭い窓では後ろから欠けるので、何が起きるかを先に言う。 */
export function beatenText(racks: Racks, lines: Lines, id: MacroId): string | null {
  const beaten = beatenIn(racks, lines, id);
  if (beaten.length === 0) return null;
  const names = beaten.map(({ param }) => `「${paramText(param)}」`).join("");
  return beaten.length === targetsOf(racks, id).length
    ? `マクロの線は何も動かしません: ${names}(どれも自分の線が先)`
    : `マクロの線では動かない先: ${names}(自分の線が先)`;
}

/** 同じところ (クリップか曲) にある、マクロとその先の線の、どちらが勝つか。`target` の線を見せるときに言う。言うことがなければ null。 */
export function rivalText(racks: Racks, lines: Lines, target: LaneTarget): string | null {
  if (target.type === "macro") return beatenText(racks, lines, target.macro);
  const own = laneKey(target);
  const over = aimsOf(racks, lines).find((aim) => aim.macro !== null && laneKey(aim.target) === own);
  return over === undefined ? null : "マクロの線の先です。ここに線を描くと、こちらが先になります";
}

/** 鳴っている `lines` が、曲 (`song`) の線 `target` の動かすものを、どれだけ先に動かすか。マクロの線なら、その先のうち。動かさなければ null。 */
export function taken(
  lines: readonly { target: LaneTarget; sounds: boolean }[],
  { racks, lines: song = [] }: { racks?: Racks; lines?: Lines | undefined },
  target: LaneTarget,
): "all" | "some" | null {
  const sounding = aimsOf(racks, lines).filter(({ line }) => line.sounds);
  const here = new Set(sounding.map((aim) => laneKey(aim.target)));
  const own =
    target.type === "macro" ? aimsOf(racks, song).filter(({ macro }) => macro === target.macro) : [{ target }];
  const count = own.filter((aim) => here.has(laneKey(aim.target))).length;
  if (count === 0) return null;
  return count === own.length ? "all" : "some";
}

/** `track` のクリップ (スロットと配置) の、名前と線の先。 */
const linedClips = ({ clips, song }: ChainHost) => [
  ...(clips?.list ?? []).flatMap((clip) => (clip === null ? [] : [{ name: clip.name, lines: clip.envelopes ?? [] }])),
  ...(song?.list ?? []).map(({ clip }) => ({
    name: clip.name,
    lines: (clip.lines ?? []).map((target) => ({ target })),
  })),
];

/** `rack` をほどくと、マクロの線が先ごとに分かれて、線が多すぎるところと、その数。なければ null。 */
export function overfull(host: ChainHost, rack: Rack): { where: string; count: number } | null {
  const mine = new Set(macrosOf(rack).map(({ id }) => id));
  const places = [
    ...linedClips(host).map(({ name, lines }) => ({ where: `クリップ「${name}」`, lines })),
    { where: "曲", lines: host.lines ?? [] },
  ];
  return (
    places
      .map(({ where, lines }) => {
        const kept = lines.filter(({ target }) => target.type !== "macro" || !mine.has(target.macro));
        const opened = aimsOf<{ target: LaneTarget }>([rack], lines).filter(({ macro }) => macro !== null);
        return { where, count: kept.length + opened.length };
      })
      .find(({ count }) => count > LIMITS.envelopes) ?? null
  );
}
