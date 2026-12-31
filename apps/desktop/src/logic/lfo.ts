// トラックの LFO の欄: 何が並び、何を送るか。DOM に依存しない。
import type {
  Device,
  DeviceId,
  Lfo,
  LfoId,
  LfoRate,
  LfoShape,
  Project,
  Track,
  TrackId,
  TransportSettings,
} from "../types";
import type { Intent, ScreenCommand } from "./action";
import { applies } from "./devices";
import { valuesOf, laneKey, partIn, pointingAt, storedIn, UNUSED } from "./laneValues";
import { plain, scaleOf, type LaneTarget } from "./laneScale";
import { barOf } from "./lfoRate";
import { percentEdit, typedPercent } from "./percent";
import { targetText } from "./mapWords";
import type { Direction } from "./trackCommands";
import { LIMITS } from "../parameters";

/** 値の、画面での名前。 */
export const LFO_NAMES = { rate: "速さ", phase: "始まり", depth: "量" } as const;
/** つまみを押して足した先の、はじめの量。 */
const FIRST_DEPTH = 0.1;

export const SHAPE_NAMES: Readonly<Record<LfoShape, string>> = {
  sine: "サイン",
  triangle: "三角",
  saw_up: "のこぎり ↗",
  saw_down: "のこぎり ↘",
  square: "四角",
  sample_hold: "S&H",
};
const isShape = (name: string): name is LfoShape => Object.hasOwn(SHAPE_NAMES, name);
export const SHAPES: readonly LfoShape[] = Object.keys(SHAPE_NAMES).filter((name) => isShape(name));

/** LFO 1 つの指し方。 */
export interface LfoAt {
  track: TrackId;
  lfo: LfoId;
}
/** LFO の、矢印とドラッグで動かす値 1 つ: 始まりか、先 1 つの量。 */
export type LfoPart = LfoAt & ({ part: "phase" } | { part: "depth"; target: LaneTarget });

const refs = ({ track, lfo }: LfoAt) => ({ track: { id: track }, lfo: { id: lfo } });
export const lfosOf = ({ lfos = [] }: Pick<Track, "lfos">): readonly Lfo[] => lfos;
const lfoIn = (project: Project, { track, lfo }: LfoAt) =>
  project.tracks.find(({ id }) => id === track)?.lfos?.find(({ id }) => id === lfo);

/** 1 小節のサインを足す。 */
export const addLfo =
  (track: TrackId): Intent =>
  ({ transport }) => ({
    type: "lfo_add",
    track: { id: track },
    shape: "sine",
    rate: { beats: barOf(transport.time_signature) },
  });
export const removeLfo = (at: LfoAt): ScreenCommand => ({ type: "lfo_remove", ...refs(at) });
export const setShape = (at: LfoAt, shape: LfoShape): ScreenCommand => ({ type: "lfo_set_shape", ...refs(at), shape });
export const setRate = (at: LfoAt, rate: LfoRate): ScreenCommand => ({ type: "lfo_set_rate", ...refs(at), rate });
/** 種の、いちばん大きい値 (32 ビット)。これより大きいと、アプリは依頼そのものを読めない。 */
const MAX_SEED = 4_294_967_295;
/** 打った種。0 以上、{@link MAX_SEED} 以下の整数でなければ null。 */
export function setSeed(at: LfoAt, typed: string): ScreenCommand | null {
  const seed = /^\s*\d+\s*$/u.test(typed) ? Number(typed) : Number.NaN;
  return seed <= MAX_SEED ? { type: "lfo_set_seed", ...refs(at), seed } : null;
}

const depthOf = (lfo: Lfo | undefined, key: string) =>
  lfo?.targets.find(({ target }) => laneKey(target) === key)?.depth;
/** いまの、動かす値。もう無ければ null。 */
export function partValue(project: Project, at: LfoPart): number | null {
  const lfo = lfoIn(project, at);
  return (at.part === "phase" ? lfo?.phase : depthOf(lfo, laneKey(at.target))) ?? null;
}

const LEAST = { phase: 0, depth: -1 } as const;
/** 範囲に収めて、1 % (細かくなら 0.1 %) の目にそろえる。 */
export function partAt({ part }: LfoPart, value: number, fine: boolean): number {
  const steps = fine ? 1000 : 100;
  return Math.min(1, Math.max(LEAST[part], Math.round(value * steps) / steps)) + 0;
}
export const leastOf = ({ part }: LfoPart): number => LEAST[part];

function setting(at: LfoPart, value: number): ScreenCommand {
  if (at.part === "phase") return { type: "lfo_set_phase", ...refs(at), phase: value };
  return { type: "lfo_set_depth", ...refs(at), target: pointingAt(at.target), depth: value };
}
/** 値を決める。先がもう動かされていなければ、足し直さない。 */
export const setPart =
  (at: LfoPart, value: number): Intent =>
  (project) => {
    const now = partValue(project, at);
    return now === null || plain(now) === value ? null : setting(at, value);
  };
/** 値が同じか。アプリの持つ 32-bit の数と、画面で決めた数を、同じ目で見る。 */
export const samePart = (a: number, b: number): boolean => plain(a) === plain(b);
/** `from` から動かして `value` で離した。送るときに `from` でなくなっていたら、送らない。 */
export const turnPart =
  (at: LfoPart, from: number, value: number): Intent =>
  (project) => {
    const now = partValue(project, at);
    return now !== null && samePart(now, from) ? setPart(at, value)(project) : null;
  };
/** 矢印 1 回ぶん動かす: 5 % (細かくなら 1 %)。 */
export const stepPart =
  (at: LfoPart, direction: Direction, fine: boolean): Intent =>
  (project) => {
    const now = partValue(project, at);
    return now === null ? null : setPart(at, partAt(at, now + direction * (fine ? 0.01 : 0.05), true))(project);
  };

export const partText = ({ part }: LfoPart, value: number): string =>
  `${part === "depth" && value > 0 ? "+" : ""}${percentEdit(value)} %`;
/** 打った % を値にする。読めなければ null。 */
export const typedPart = typedPercent;

/** 先を足す。もう動かしていれば、何も変えない。 */
export const addTarget =
  (at: LfoAt, target: LaneTarget): Intent =>
  (project) => {
    const lfo = lfoIn(project, at);
    return lfo === undefined || depthOf(lfo, laneKey(target)) !== undefined
      ? null
      : setting({ ...at, part: "depth", target }, FIRST_DEPTH);
  };
export const clearTarget = (at: LfoAt, target: LaneTarget): ScreenCommand => ({
  type: "lfo_clear_target",
  ...refs(at),
  target: pointingAt(target),
});

/** 選べる先 1 つ。`map` は、画面の部品の名前 (`data-map`)。 */
export interface LfoOption {
  key: string;
  target: LaneTarget;
  label: string;
  map: string;
  moved: boolean;
}
/** `lfo` が動かせる、同じトラックの値のすべて。線の引ける値 (`linear`) だけ。いまの音源が使わない値は、もう動かしているものだけ。 */
export const targetGroups = (project: Project, track: Track, lfo: Lfo) =>
  valuesOf(project, track, (automation) => automation === "linear")
    .map(({ label, options }) => ({
      label,
      options: options.flatMap(({ key, target, label: name, used }): LfoOption[] => {
        const moved = depthOf(lfo, key) !== undefined;
        return used || moved ? [{ key, target, label: name, map: targetText(partIn(track.id, target)), moved }] : [];
      }),
    }))
    .filter(({ options }) => options.length > 0);

/** 先 1 つの札。`idle` は、いま動かしても聞こえない理由。 */
export interface Chip {
  key: string;
  target: LaneTarget;
  name: string;
  depth: number;
  idle: string | null;
}
function idleOf(track: Track, target: LaneTarget): string | null {
  const stored = storedIn(track, target);
  if (stored !== undefined && scaleOf(target).isOff(stored)) return "つまみがオフなので、動かない";
  const isUnused = (own: Device) =>
    target.type === "device_param" && own.id === target.device && !applies(own, target.param);
  if (track.devices.some(isUnused)) return UNUSED;
  const passed = (id: DeviceId) => track.devices.some((device) => device.id === id && device.bypassed);
  return target.type === "device_param" && passed(target.device) ? "デバイスがバイパス中なので、聞こえない" : null;
}
export function chipsOf(project: Project, track: Track, lfo: Lfo): readonly Chip[] {
  const groups = targetGroups(project, track, lfo);
  return lfo.targets.map(({ target, depth }) => {
    const key = laneKey(target);
    const group = groups.find(({ options }) => options.some((option) => option.key === key));
    const label = group?.options.find((option) => option.key === key)?.label ?? key;
    const name = target.type === "device_param" ? `${group?.label ?? ""} ${label}` : label;
    return { key, target, name, depth, idle: idleOf(track, target) };
  });
}

/** LFO を、もう足せない理由。 */
export const addLfoRefusal = (track: Track): string | null =>
  lfosOf(track).length >= LIMITS.lfos ? `LFO は、トラック 1 つに ${LIMITS.lfos} 個まで` : null;
/** 先を、もう足せない理由。 */
export const addTargetRefusal = (lfo: Lfo): string | null =>
  lfo.targets.length >= LIMITS.lfo_targets ? `先は、LFO 1 つに ${LIMITS.lfo_targets} 個まで` : null;

/** 曲のループが 1 周より短いとき、そのこと。形が途中で頭に戻る。 */
export function loopNote({ rate }: Lfo, { loop }: Pick<TransportSettings, "loop">): string | null {
  const length = loop.end - loop.start;
  return loop.enabled && "beats" in rate && length < rate.beats
    ? "曲のループが 1 周より短いので、形の途中で折り返す"
    : null;
}

/** つまみの塗り。量は、まん中 (0) から。 */
export function dialFill(at: LfoPart, value: number): { left: string; width: string } {
  const least = leastOf(at);
  const place = (own: number) => ((own - least) / (1 - least)) * 100;
  const [from, to] = [Math.min(place(0), place(value)), Math.max(place(0), place(value))];
  return { left: `${from}%`, width: `${to - from}%` };
}

/** 部品の名前 (フォーカスを継ぐときに使う): LFO の行か、その先の札 (`key` が空なら、先を足すところ)。 */
export const partName = (lfo: LfoId, key?: string): string => (key === undefined ? `${lfo}` : `${lfo}:${key}`);
export const ADD_PART = "add";
/** 一覧の部品が、自分の名前を書く属性。 */
export const PART_ATTRIBUTE = "data-part";
export const partMark = (name: string): { [PART_ATTRIBUTE]: string } => ({ [PART_ATTRIBUTE]: name });
/** 先を選んでいるあいだの、部品の名前: 終えるボタンが、`lfo` の先を足すところに代わる。 */
export const mapParts = (lfo: LfoId): readonly string[] => [partName(lfo, ""), partName(lfo), ADD_PART];
/** 上から順の、部品の名前。札のうしろは、先を足すところ (最後の札が消えたら、そこへ)、その行。もう足せない LFO には、足すところがない。最後は、足すボタン。 */
export const partsOf = (track: Track): readonly string[] => [
  ...lfosOf(track).flatMap((lfo) =>
    lfo.targets
      .map(({ target }) => partName(lfo.id, laneKey(target)))
      .concat(addTargetRefusal(lfo) === null ? partName(lfo.id, "") : [], partName(lfo.id)),
  ),
  ADD_PART,
];
