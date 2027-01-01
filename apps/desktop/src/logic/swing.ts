// いま、LFO が揺らしているつまみ。帯は、鳴っているもとの値のまわりに、揺れの届くところを描く: もとの値は、手で上書きしていればつまみの値、
// エンベロープが動かしていれば線の値、どちらでもなければつまみの値 (Rust の crates/aoto-core/src/lfo.rs と同じ順。どの線が動かしているかの答え合わせ: src/logic/driven.test.ts)。
import type { View } from "../types";
import { drives, heardAt, nameOf, soundingIn, type Drive } from "./driven";
import { lineAt, type Points } from "./lanePoints";
import { scaleOf, type LaneTarget } from "./laneScale";
import { clipProgress } from "./launch";
import { lineHostsOf } from "./lineHost";
import { percentEdit } from "./percent";
import { reachOf, swungAt, travelOf, type Pull, type Travel } from "./lfoWave";
import type { Moment } from "./playhead";

/** 鳴っているクリップの線。 */
interface Line {
  /** 要約に付いていなければ null: 値が分からない。長すぎる線 (Rust の `SWUNG_POINTS`) と、曲の配置の中の線と、曲の時間の線と、マクロの線。 */
  points: Points | null;
  length: number;
  /** クリップの頭がある拍。音声スレッドがまだ受け取っていなければ null。 */
  origin: number | null;
}
export interface Swing {
  target: LaneTarget;
  travel: Travel;
  pulls: readonly Pull[];
  /** もとの値を決めている線。なければ null (つまみの値)。 */
  line: Line | null;
}

type Seen = Pick<View, "project" | "playhead">;

/** 点を持っていない線。 */
const UNREAD: Line = { points: null, length: 0, origin: null };

/** `name` の先を動かしている線。起動したクリップのものでなければ、点は読んでいない。 */
function lineOn({ project, playhead }: Seen, name: string): Line {
  for (const { track: id, clip, origin } of soundingIn(playhead)) {
    const playing = project.tracks.find((one) => one.id === id)?.clips.find((one) => one?.id === clip);
    const { envelopes = [], length_beats: length = 0 } = playing ?? {};
    const own = envelopes.find(({ target, sounds }) => nameOf(id, target) === name && sounds);
    if (own !== undefined) return { points: own.points ?? null, length, origin };
  }
  return UNREAD;
}

/** `name` のもとの値を決めている線。つまみの値なら null。 */
function baseLine(view: Seen, name: string, drive: Drive | undefined): Line | null {
  if (drive === "by_macro") return UNREAD;
  return drive === "driven" ? lineOn(view, name) : null;
}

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
        const line = baseLine(view, name, driven.get(name));
        const { pulls } = found.get(name) ?? { pulls: [] };
        found.set(name, { target, travel, line, pulls: [...pulls, { number: index + 1, lfo, depth }] });
      }
  return found;
}

/** `LFO 1、2 が ±15 % 揺らしています`。 */
export function swingText({ pulls }: Swing): string {
  const sum = pulls.reduce((all, { depth }) => all + Math.abs(depth), 0);
  return `LFO ${pulls.map(({ number }) => number).join("、")} が ±${percentEdit(sum)} % 揺らしています`;
}

/** 曲が進むと、描くものが動くか。値の分からない線の上では、何も描かないので、動かない。 */
export const swingMoves = ({ line }: Swing): boolean => line?.points !== null;

/** つまみの上に描くもの: 帯の下と上、いまの値の印 (分からなければ null)。端から端までに対する割合。 */
export interface Band {
  low: number;
  high: number;
  mark: number | null;
}

/** 位置 `moment` での帯。`value` はつまみの値。もとの値が分からなければ null: 違うところに描くくらいなら、描かない。 */
export function bandAt({ target, travel, pulls, line }: Swing, value: number, moment: Moment): Band | null {
  const scale = scaleOf(target);
  const base = line === null ? value : baseOn(line, target, moment);
  if (base === null) return null;
  const { low, high } = reachOf(pulls, travel, base);
  const now = swungAt(pulls, travel, base, moment);
  return { low: scale.heightOf(low), high: scale.heightOf(high), mark: now === null ? null : scale.heightOf(now) };
}
function baseOn({ points, length, origin }: Line, target: LaneTarget, { unwrapped }: Moment): number | null {
  if (origin === null || points === null) return null;
  const found = lineAt(points, clipProgress(unwrapped, origin, length) * length, scaleOf(target), length);
  return typeof found?.value === "number" ? found.value : null;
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
