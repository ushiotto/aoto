// いま、LFO が揺らしているつまみ。帯は、鳴っているもとの値のまわりに、揺れの届くところを描く: もとの値は、手で上書きしていればつまみの値、
// 線が動かしていれば、アプリの知らせる、いま鳴っている値 (src/logic/moving.ts)、どちらでもなければつまみの値 (Rust の crates/aoto-core/src/lfo.rs と同じ順。どの線が動かしているかの答え合わせ: src/logic/driven.test.ts)。
import type { View } from "../types";
import { drives, heardAt, nameOf } from "./driven";
import { scaleOf, type LaneTarget } from "./laneScale";
import { lineHostsOf } from "./lineHost";
import { byNote } from "./lfoStart";
import { percentEdit } from "./percent";
import { reachOf, swungAt, travelOf, type Pull, type Travel } from "./lfoWave";
import type { Moment } from "./playhead";

export interface Swing {
  target: LaneTarget;
  travel: Travel;
  pulls: readonly Pull[];
  /** もとの値を、線が決めているか。違えば、つまみの値。 */
  lined: boolean;
}

type Seen = Pick<View, "project" | "playhead">;

/** LFO が揺らしている先の、部品の名前 (`data-map`) のすべて。量が 0 のものは、数えない。`heard` は、鳴っている配置 ({@link heardAt})。 */
export function swingsOf(view: Seen, heard = heardAt(view, view.playhead.beats)): ReadonlyMap<string, Swing> {
  const found = new Map<string, Swing>();
  const driven = drives(view, heard);
  for (const { id, lfos = [] } of lineHostsOf(view.project))
    for (const [index, lfo] of lfos.entries())
      for (const { target, depth } of lfo.targets) {
        const name = nameOf(id, target);
        const travel = travelOf(target);
        if (depth === 0 || travel === null) continue;
        const drive = driven.get(name);
        const lined = drive === "driven" || drive === "by_macro";
        const { pulls } = found.get(name) ?? { pulls: [] };
        found.set(name, { target, travel, lined, pulls: [...pulls, { number: index + 1, lfo, depth }] });
      }
  return found;
}

/** `LFO 1、2 が ±15 % 揺らしています`。 */
export function swingText({ pulls }: Swing): string {
  const sum = pulls.reduce((all, { depth }) => all + Math.abs(depth), 0);
  const names = pulls.map(({ number, lfo }) => `${number}${byNote(lfo) ? " (ノートごと)" : ""}`);
  return `LFO ${names.join("、")} が ±${percentEdit(sum)} % 揺らしています`;
}

/** つまみの上に描くもの: 帯の下と上、いまの値の印 (分からなければ null)。端から端までに対する割合。 */
export interface Band {
  low: number;
  high: number;
  mark: number | null;
}

/** 位置 `moment` での帯。`base` は、揺れる前の値。分からなければ null: 違うところに描くくらいなら、描かない。 */
export function bandAt({ target, travel, pulls }: Swing, base: number | null, moment: Moment): Band | null {
  if (base === null) return null;
  const scale = scaleOf(target);
  const { low, high } = reachOf(pulls, travel, base);
  const now = swungAt(pulls, travel, base, moment);
  return { low: scale.heightOf(low), high: scale.heightOf(high), mark: now === null ? null : scale.heightOf(now) };
}

/** 帯を、描き直すかを決められる文字にする (0.1 % 動くまでは同じ)。 */
export const bandText = (band: Band | null): string =>
  band === null
    ? ""
    : [band.low, band.high, band.mark].map((at) => (at === null ? "" : (at * 100).toFixed(1))).join("/");
/** {@link bandText} の、CSS の書き方。 */
export function bandStyles(text: string) {
  const [low = "", high = "", mark = ""] = text.split("/");
  if (low === "") return null;
  return {
    band: { left: `${low}%`, width: `${(Number(high) - Number(low)).toFixed(1)}%` },
    mark: mark === "" ? null : { left: `${mark}%` },
  };
}
