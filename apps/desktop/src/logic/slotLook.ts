// スロット 1 つの見た目を決めるもののすべて。値だけで持つ: アプリの答えが届くたびに全部のスロット (大きい曲で 2,304 個) を描き直さず、
// 見た目が変わったものだけを描く (src/components/SlotButton.tsx)。
import type { Scene, SceneId, SlotPhase, SlotState, Track, View } from "../types";
import { pointerOf, type Carry, type SlotMark } from "./clipMoves";
import { soundPart } from "./clips";
import { clipTitle, emptyTitle, phaseOf, slotClasses } from "./launch";
import { outlineOf, type OutlineOf } from "./sampleState";
import { isRecordedInto, isSelected, type Slot, type SlotView } from "./slots";

/** 状態の印と、説明に足す言葉。 */
const PHASES: Readonly<Record<SlotPhase, { mark: string; words: string }>> = {
  queued: { mark: "◷", words: "次の境界で始まる" },
  playing: { mark: "▶", words: "再生中" },
  stopping: { mark: "■", words: "次の境界で止まる" },
};

/** スロットの中の小さい波形: どの音の、どの区間か (ファイルの長さを 1 とする)。 */
export interface SlotSound extends OutlineOf {
  from: number;
  to: number;
}

export interface SlotLook {
  track: Track["id"];
  scene: SceneId;
  /** 状態と印の、CSS のクラス。 */
  classes: string;
  /** 読み上げる名前。 */
  label: string;
  /** 重ねると出る説明。 */
  title: string;
  selected: boolean;
  recording: boolean;
  /** クリップの名前と、その前に出す印。空なら null。 */
  name: string | null;
  sign: string;
  /** 終わったあとに、することがあるか。 */
  follows: boolean;
  /** 運んでいるもの (クリップか、一覧からの音) の元か、行き先か。 */
  mark: SlotMark | null;
  /** ここに置かれるものの名前。 */
  landing: string | null;
  sound: SlotSound | null;
}

/** 運んでいるもののうち、スロットに見えること (src/hooks/useCarrying.ts)。 */
interface Carried {
  carry: Carry | null;
  markAt: (track: Track, scene: Scene) => SlotMark | null;
  label: string;
}

/** 見た目を決めるのに要るもの。 */
export interface SlotScene {
  view: View;
  track: Track;
  /** このトラックの、止まっていないスロット。 */
  active: readonly SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない。 */
  moving: boolean;
  selected: Slot | null;
  carrying: Carried;
}

function soundOf(view: View, clip: SlotView["clip"]): SlotSound | null {
  const part = soundPart(view.project, clip);
  if (part === null) return null;
  return { ...outlineOf(view, part.asset), from: part.from, to: part.to };
}

export function slotLook({ view, track, active, moving, selected, carrying }: SlotScene, slot: SlotView): SlotLook {
  const { scene, clip, number } = slot;
  const phase = phaseOf(active, clip);
  const isChosen = isSelected(selected, track, scene);
  const recording = isRecordedInto(view, { track: track.id, scene: scene.id });
  const mark = carrying.markAt(track, scene);
  const { carry } = carrying;
  const classes = [
    "clip",
    clip === null && "empty",
    slotClasses(active, clip).trim(),
    phase !== null && moving && "moving",
    recording && "recording",
    isChosen && "selected",
    mark,
    mark === "lifted" && carry?.dragging === true && pointerOf(carry),
  ];
  return {
    track: track.id,
    scene: scene.id,
    classes: classes.filter(Boolean).join(" "),
    label: `${track.name} シーン${number} ${clip?.name ?? (recording ? "録音中" : "空")}`,
    title: clip ? clipTitle(track, clip, phase === null ? "" : PHASES[phase].words) : emptyTitle(track, active),
    selected: isChosen,
    recording,
    name: clip?.name ?? null,
    sign: phase === null ? "▶" : PHASES[phase].mark,
    follows: Boolean(clip?.launch.follow),
    mark,
    landing: mark === "landing" ? carrying.label : null,
    sound: soundOf(view, clip),
  };
}

/** 2 つの、値だけでできたものが同じか (`but` は比べない)。スロットの数だけ呼ばれるので、何も作らずに比べる。 */
function isEven<T extends object>(one: T, other: T, but?: keyof T): boolean {
  for (const key in one) {
    if (key !== but && !Object.is(one[key], other[key])) return false;
  }
  return true;
}

/** 同じ見た目か。同じなら、描き直さない。 */
export function sameLook(one: SlotLook, other: SlotLook): boolean {
  const [a, b] = [one.sound, other.sound];
  return isEven(one, other, "sound") && (a === null || b === null ? a === b : isEven(a, b));
}
