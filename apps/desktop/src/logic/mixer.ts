// ミキサー (トラックのストリップとマスター) を画面から動かすときの Command と、値の表示。DOM に依存しない。
import { MIX_PARAMETERS } from "../parameters";
import type { MixParam, Monitor, Project, Strip, Track, Rack } from "../types";
import type { Intent } from "./action";
import type { Stepped } from "./stepped";
import type { Direction } from "./trackCommands";

/** 1 刻み。音量は 1 dB、パンは 1/10。 */
// oxlint-disable-next-line aoto/no-hand-table -- 1 回押して動く量は、画面だけの決めごと。Rust の表にあるのは、範囲と既定値と単位
const STEPS: Readonly<Record<MixParam, number>> = { volume_db: 1, pan: 0.1 };

/** `now` から 1 刻み動かした値。範囲は、Rust の表 (MIX_PARAMETERS) から。端で動かないときは null。 */
export function stepped(param: MixParam, now: number, direction: Direction): number | null {
  const { min, max } = MIX_PARAMETERS[param];
  const moved = Math.round((now + direction * STEPS[param]) * 10) / 10;
  const next = Math.min(max, Math.max(min, moved));
  return next === now ? null : next;
}

/** `project` の中の、いまのそのトラックのストリップ。もう無ければ undefined。 */
const stripOf = (project: Project, track: Track): Strip | undefined =>
  project.tracks.find((candidate) => candidate.id === track.id)?.strip;

/** ストリップの値を、いまの値から 1 刻み動かす。 */
export const stepMix = (track: Track, param: MixParam, direction: Direction): Stepped => ({
  of: { type: "track_mix", track: { id: track.id }, param },
  stepped: (project) => {
    const strip = stripOf(project, track);
    const value = strip === undefined ? null : stepped(param, strip[param], direction);
    return value === null ? null : { type: "track_set_mix", track: { id: track.id }, param, value };
  },
});

// 切り替えも、送る直前の値を裏返す: 答えを待たずに 2 度押せば、元に戻る。

export const toggleMute =
  (track: Track): Intent =>
  (project) => {
    const strip = stripOf(project, track);
    return strip === undefined ? null : { type: "track_set_mute", track: { id: track.id }, muted: !strip.muted };
  };

export const toggleSolo =
  (track: Track): Intent =>
  (project) => {
    const strip = stripOf(project, track);
    return strip === undefined ? null : { type: "track_set_solo", track: { id: track.id }, soloed: !strip.soloed };
  };

export const toggleOff =
  (track: Track): Intent =>
  (project) => {
    const strip = stripOf(project, track);
    return strip === undefined ? null : { type: "track_set_off", track: { id: track.id }, off: !strip.off };
  };

/** オフのボタンの説明。`by` は、外側のオフのグループの名前 (なければ null)。 */
export const offTitle = (by: string | null): string =>
  by === null
    ? "オフ: 音も計算も止める。センドと、ほかのトラックのコンプレッサーを動かす音 (鍵) も止まる。クリップは進み続ける"
    : `グループ ${by} がオフなので、このトラックも鳴らない`;

export const toggleArm =
  (track: Track): Intent =>
  (project) => {
    const strip = stripOf(project, track);
    return strip === undefined ? null : { type: "track_set_arm", track: { id: track.id }, armed: !strip.armed };
  };

export const setMonitor =
  (track: Track, monitor: Monitor): Intent =>
  (project) => {
    const now = stripOf(project, track)?.monitor;
    return now === undefined || now === monitor
      ? null
      : { type: "track_set_monitor", track: { id: track.id }, monitor };
  };

export const stepMaster = (direction: Direction): Stepped => ({
  of: { type: "master_volume" },
  stepped: (project) => {
    const volume = stepped("volume_db", project.master.volume_db, direction);
    return volume === null ? null : { type: "master_set_volume", volume_db: volume };
  },
});

/** パンの表示 ("C"、"L50"、"R100")。 */
export function formatPan(pan: number): string {
  const amount = Math.round(Math.abs(pan) * 100);
  if (amount === 0) return "C";
  return `${pan < 0 ? "L" : "R"}${amount}`;
}

/** 欄を開くボタンの説明に足す、ラックの数。なければ空。 */
export const rackCount = (racks: readonly Rack[] = []): string => (racks.length === 0 ? "" : ` ラック ${racks.length}`);
