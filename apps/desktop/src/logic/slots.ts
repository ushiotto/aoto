// セッションのマス目 (トラック × シーン) と、そこで選ぶ・鳴らす操作。DOM に依存しない。
// 「どれか」は ID で決める。並びの位置は、表示する番号にだけ使う。
import type { Clip, ClipId, Project, Runtime, Scene, SceneId, Track, TrackId } from "../types";
import type { ScreenCommand } from "./action";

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

/** トラックのスロットを、シーンの順に。`track.clips` はシーンと同じ並び。 */
export function slotsOf(track: Track, scenes: readonly Scene[]): SlotView[] {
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

/** トラックが鳴らしているクリップの ID。止まっていれば null。再生の状態はプロジェクトの外 (`view.runtime`) にある。 */
export function playingClip(runtime: Runtime, track: Track): ClipId | null {
  return runtime.playing.find((entry) => entry.track === track.id)?.clip ?? null;
}

/**
 * クリップのスロットをクリックしたときの操作。`playing` は、そのトラックが鳴らしているクリップ ({@link playingClip})。
 * クリップがあれば再生して開く。空なら再生中のトラックを止め、止まっていれば新しいクリップを作って開く。
 * 対象は ID で指す (トラック・シーン・クリップ)。
 */
export function clipClick(
  track: Track,
  slot: SlotView,
  playing: ClipId | null,
): { command: ScreenCommand; select: boolean } {
  const target = { id: track.id };
  if (slot.clip) {
    return { command: { type: "clip_launch", track: target, scene: { clip: slot.clip.id } }, select: true };
  }
  if (playing !== null) return { command: { type: "track_stop", track: target }, select: false };
  return {
    command: { type: "clip_set", track: target, scene: { id: slot.scene.id }, name: `Clip ${slot.number}` },
    select: true,
  };
}
