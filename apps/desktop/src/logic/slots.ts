// セッションのマス目 (トラック × シーン) と、そこで選ぶ・鳴らす操作。DOM に依存しない。
// 「どれか」は ID で決める。並びの位置は、表示する番号にだけ使う。
import type { Clip, Host, Project, Scene, SceneId, SlotState, Track, TrackId, TrackRole } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { hasClips, takesNotes } from "./clips";

/** デバイスのチェーンの持ち主の名前: トラック (リターン・グループも) の ID か、マスター。 */
export type HostId = Host<TrackId>;

/** スロット (あるトラックの、あるシーンの行)。並びが変わっても、同じスロットを指し続ける。 */
export interface Slot {
  track: TrackId;
  scene: SceneId;
}

/** 描くスロット 1 つ。 */
export interface SlotView {
  scene: Scene;
  /** 入っているクリップ。空なら null。 */
  clip: Clip | null;
  /** 表示するシーンの番号 (1 始まり)。対象を指すのには使わない。 */
  number: number;
}

/** スロットのないトラックの列に出す、役割の名前。 */
export const ROLE_NAMES: Readonly<Record<TrackRole, string>> = {
  track: "Track",
  audio: "Audio",
  return: "Return",
  group: "Group",
};

/** トラックのスロットを、シーンの順に。`track.clips` はシーンと同じ並び。リターンとグループには、スロットがない。 */
export function slotsOf(track: Track, scenes: readonly Scene[]): SlotView[] {
  if (!hasClips(track)) return [];
  return scenes.map((scene, index) => ({ scene, clip: track.clips[index] ?? null, number: index + 1 }));
}

/** そのスロットが、選ばれているものか。 */
export function isSelected(selected: Slot | null, track: Track, scene: Scene): boolean {
  return selected?.track === track.id && selected.scene === scene.id;
}

/**
 * 選ばれているスロットのトラックとクリップ。トラックかシーンがなくなっていたら、またはスロットが空なら null
 * (CLI が消したあと、消えたものを編集しない)。
 */
export function openClip(project: Project, selected: Slot | null): { track: Track; clip: Clip } | null {
  if (selected === null) return null;
  const track = project.tracks.find((candidate) => candidate.id === selected.track);
  const slot = track && slotsOf(track, project.scenes).find(({ scene }) => scene.id === selected.scene);
  return track && slot?.clip ? { track, clip: slot.clip } : null;
}

/**
 * スロットを 1 度押したときの操作。`active` は、そのトラックの、止まっていないスロット (src/logic/launch.ts の activeSlots)。
 * クリップがあれば起動して開く (境界を待つか、もう一度押すと止まるかは、アプリが設定から決める)。
 * 空なら、止めるだけ: 鳴っているか待っているトラックを次の境界で止め、もう止まるのを待っているなら、すぐに止める。
 * 何も鳴っていなければ、何もしない (null)。クリップを作るのは、別の操作 ({@link createClip}): 止めるつもりの連打が、
 * クリップを作らないように。選びもしない: 選ぶとピアノロールが開け閉めされて行がずれ、ダブルクリックの 2 打めが、
 * 隣のスロットに当たる。
 * 対象は ID で指す (トラック・シーン・クリップ)。
 */
export function clipClick(
  track: Track,
  slot: SlotView,
  active: readonly SlotState[],
): { command: ScreenCommand; select: boolean } | null {
  const target = { id: track.id };
  if (slot.clip) {
    return { command: { type: "clip_launch", track: target, scene: { clip: slot.clip.id } }, select: true };
  }
  if (active.length === 0) return null;
  if (active.every(({ phase }) => phase === "stopping")) {
    return { command: { type: "track_stop_now", track: target }, select: false };
  }
  return { command: { type: "track_stop", track: target }, select: false };
}

/**
 * 空のスロットに、新しいクリップを作る。送る直前の中身から決める: もうクリップがあるか、トラックかシーンがなければ、
 * 何も送らない (続けて押しても、作るのは 1 つ)。オーディオトラックにも送らない (ノートのクリップは置けない)。
 */
export const createClip =
  (at: Slot): Intent =>
  (project) => {
    const track = project.tracks.find((candidate) => candidate.id === at.track);
    const slot = track && slotsOf(track, project.scenes).find(({ scene }) => scene.id === at.scene);
    if (track === undefined || slot === undefined || slot.clip !== null || !takesNotes(track)) return null;
    return { type: "clip_set", track: { id: track.id }, scene: { id: slot.scene.id }, name: `Clip ${slot.number}` };
  };

/**
 * ダブルクリックでクリップを作ってよいスロット。押すたびに呼び、`before` には前の答えを渡す。`detail` は、続けて何度めの
 * クリックか (`MouseEvent.detail`)。最初の 1 打から、トラックで何も鳴っても待ってもいなかったときだけ、そのスロット:
 * 1 打めが止める操作だったら、続きの連打は (その間に止まっても) 作らない。
 */
export function creatable(
  before: SceneId | null,
  slot: SlotView,
  active: readonly SlotState[],
  detail: number,
): SceneId | null {
  const idle = slot.clip === null && active.length === 0;
  return idle && (detail <= 1 || before === slot.scene.id) ? slot.scene.id : null;
}
