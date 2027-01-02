// クリップを別のスロットへ移す・写す・下へ複製する操作: ドラッグの途中、切り取り・コピーで持っているもの、置けるかどうか、送る Command。
// DOM に依存しない。「どれか」は ID で決める。置けるかどうかの決まりは、Rust の `Project::vacant` と同じ
// (答え合わせ: src/test/clipPlaces.test.ts)。
import type { ClipId, ClipSummary, PlacedClipSummary, Project, Request, Scene, Track, TrackId, View } from "../types";
import type { Intent, ScreenCommand } from "./action";
import type { PadPlace } from "./foundPads";
import { clipIn, clipsOf, isNoteClip, mayBeThere } from "./clips";
import { isSelected, isSlotThere, type Slot, slotAt, slotOf } from "./slots";

/** 置き方: 移す (元は空になる) か、写す (元も残る)。 */
export type Way = "move" | "copy";

/** 持っているクリップと、持ったときにあったスロット。 */
interface Held {
  clip: ClipId;
  from: Slot;
}

/** ⌘X (移す) か ⌘C (写す) で持っているクリップ。画面だけの状態。 */
export interface Lifted extends Held {
  way: Way;
}

/** 画面の上の点 (CSS ピクセル)。 */
interface Point {
  x: number;
  y: number;
}

/** 押したところ。{@link DRAG_THRESHOLD} だけ動くまでは、クリック。 */
interface Grip extends Held {
  start: Point;
}

/** ドラッグ中のクリップ。`over` は、ポインターの下のスロット (なければ null)。 */
export interface ClipDrag extends Lifted {
  over: Slot | null;
}

/** 掴んでいるもの: 押しただけか、運んでいるか。どちらも、やめられるし、クリップが動けば終わる。 */
export type Hold = Grip | ClipDrag;

/** ポインターのいるところ: 点、その下のスロット、Option を押しているか。 */
export interface Pointing {
  point: Point;
  over: Slot | null;
  /** その下の、ドラムのパッドのマス。クリップは、そこには置けない。 */
  pad?: PadPlace | null;
  /** その下の、音源の中身のトラック (src/logic/foundSource.ts)。クリップは、そこには置けない。 */
  source?: TrackId | null;
  copying: boolean;
}

/** これだけ動いたら (CSS ピクセル)、クリックではなくドラッグ。手が少しぶれただけのクリックは、クリックのまま。 */
export const DRAG_THRESHOLD = 5;

const sameSlot = (a: Slot, b: Slot | null) => a.track === b?.track && a.scene === b.scene;

/** スロット `from` のクリップを押した。空なら null (空のスロットは、掴めない)。 */
export function gripClip(clip: ClipSummary | null, from: Slot, start: Point): Grip | null {
  return clip && { clip: clip.id, from, start };
}

/** 運んでいるなら、それ。押しただけなら null。 */
export const dragOf = (hold: Hold | null): ClipDrag | null => (hold !== null && "way" in hold ? hold : null);

const isDragged = (start: Point, { x, y }: Point): boolean => Math.hypot(x - start.x, y - start.y) >= DRAG_THRESHOLD;

const isPointing = (drag: ClipDrag, { over, copying }: Pointing): boolean =>
  (drag.way === "copy") === copying && (over === null ? drag.over === null : sameSlot(over, drag.over));

/**
 * ポインターが動いた・下のものが動いた・Option が変わった。何も変わらなければ、同じ `hold` を返す (描き直さない)。
 * 画面の印も、読み上げも、離したときの Command も、ここで決まる 1 つの状態から作る。
 */
export function dragOver(hold: Hold, seen: Pointing): Hold {
  if ("start" in hold ? !isDragged(hold.start, seen.point) : isPointing(hold, seen)) return hold;
  return { clip: hold.clip, from: hold.from, way: seen.copying ? "copy" : "move", over: seen.over };
}

/** 掴んだスロットに、まだあるか。スロットの中身が分からないあいだは、まだあるとみなす: 分かったときに、また確かめる。 */
function isAt(project: Project, { clip, from }: Held): boolean {
  const track = project.tracks.find(({ id }) => id === from.track);
  if (track && clipsOf(track) === null) return isSlotThere(project, from);
  return slotAt(project, from)?.slot.clip?.id === clip;
}

/**
 * まだ掴んでいられるもの。掴んだクリップが、掴んだスロットからいなくなったら (消えた・動かされた・Undo された)、または、ポインターの下の
 * スロットがトラックかシーンごと消えたら、null: そこで終わり、同じものが戻ってきても続けない。
 */
export function liveHold(hold: Hold | null, project: Project): Hold | null {
  if (hold === null || !isAt(project, hold)) return null;
  const over = dragOf(hold)?.over ?? null;
  return over === null || isSlotThere(project, over) ? hold : null;
}

/** 持っているクリップのうち、`project` でもまだ使えるもの。切り取ったものは、同じスロットにあるあいだだけ (貼ったら、終わる)。 */
export function stillLifted(lifted: Lifted | null, project: Project): Lifted | null {
  if (lifted === null) return null;
  const there = lifted.way === "move" ? isAt(project, lifted) : mayBeThere(project, lifted.clip);
  return there ? lifted : null;
}

/** 種類が違って、`clip` をそのトラックに置けない理由。置けるなら null。 */
export function wrongTrack(clip: ClipSummary | PlacedClipSummary, track: Track): string | null {
  if (isNoteClip(clip) && track.role === "audio") return "ノートのクリップは、オーディオトラックに置けません";
  if (!isNoteClip(clip) && track.role !== "audio") return "オーディオクリップは、オーディオトラックにだけ置けます";
  return null;
}

/** `clip` を、そのスロットに置けない理由。置けるなら null。 */
const refusal = (clip: ClipSummary | PlacedClipSummary, track: Track, there: ClipSummary | null): string | null =>
  wrongTrack(clip, track) ?? (there === null ? null : "もうクリップがあります (先に消すと置けます)");

/** 画面に見せる、運んでいるクリップと、いまの行き先。 */
export interface Carry extends Held {
  way: Way;
  name: string;
  /** ドラッグしているか (していなければ、⌘X か ⌘C で持っている)。 */
  dragging: boolean;
  /** 行き先。スロットの上にいない・クリップがいまあるスロットの上なら null。`refusal` は、置けない理由 (置けるなら null)。 */
  landing: { at: Slot; track: Track; scene: Scene; number: number; refusal: string | null } | null;
}

function landingAt(project: Project, clip: ClipSummary | PlacedClipSummary, at: Slot): Carry["landing"] {
  const found = slotAt(project, at);
  if (found === null) return null;
  const { track, slot } = found;
  return { at, track, scene: slot.scene, number: slot.number, refusal: refusal(clip, track, slot.clip) };
}

/** 運んでいるもの: ドラッグしていればそのクリップ、していなければ、持っているクリップ (行き先は、選んでいるスロット)。 */
export function carryOf(
  project: Project,
  drag: ClipDrag | null,
  lifted: Lifted | null,
  selected: Slot | null,
): Carry | null {
  const held = drag ?? lifted;
  const found = held && clipIn(project, held.clip);
  if (held === null || found === null) return null;
  const at = drag === null ? selected : drag.over;
  const { clip, from, way } = held;
  // 持ったあとで、画面の外から動かされていることがある (コピーは、それでも貼れる)。空いた「もとのスロット」は、行き先になる。
  const landing = at === null || sameSlot(at, slotOf(project, clip)) ? null : landingAt(project, found.clip, at);
  return { clip, from, way, name: found.clip.name, dragging: drag !== null, landing };
}

/** 離して送ったクリップ。元のスロットにいて、行き先がまだ空いているあいだだけ、行き先を見せておく。 */
export const liveDrop = (drag: ClipDrag, project: Project): ClipDrag | null =>
  liveHold(drag, project) !== null && carryOf(project, drag, null, null)?.landing?.refusal === null ? drag : null;

/** スロットに重ねて見せること: 運んでいる元、置ける行き先、置けない行き先。 */
export type SlotMark = "lifted" | "landing" | "refused";
export function markOf(carry: Carry | null, track: Track, scene: Scene): SlotMark | null {
  if (carry === null) return null;
  if (isSelected(carry.landing?.at ?? null, track, scene))
    return carry.landing?.refusal === null ? "landing" : "refused";
  const isSource = isSelected(carry.from, track, scene) && (carry.dragging || carry.way === "move");
  return isSource ? "lifted" : null;
}

/** ドラッグ中のポインターの形 (CSS のクラス)。 */
export const pointerOf = (carry: Carry): "carrying" | "copying" | "nowhere" => {
  if (carry.landing?.refusal !== null) return "nowhere";
  return carry.way === "copy" ? "copying" : "carrying";
};

/** 行き先のスロットに出す名前。 */
export const landingName = ({ way, name }: Carry): string => `${way === "copy" ? "＋" : "→"} ${name}`;

/** 読み上げる言葉。運んでいなければ空。 */
export function carryWords(carry: Carry | null): string {
  if (carry === null) return "";
  const { way, name, landing } = carry;
  const doing = way === "copy" ? "写す" : "移す";
  if (landing === null) return `「${name}」を${doing}先を選んでいます (Esc でやめる)`;
  const place = `${landing.track.name} シーン${landing.number}`;
  return landing.refusal === null ? `「${name}」を ${place} へ${doing}` : `${place} には置けません: ${landing.refusal}`;
}

const refs = ({ clip, from }: Held, to: Slot) => ({
  track: { id: from.track },
  scene: { clip },
  to_track: { id: to.track },
  to_scene: { id: to.scene },
});
/** クリップを、別のスロットへ移す。 */
const moveClip = (held: Held, to: Slot): ScreenCommand => ({ type: "clip_move", ...refs(held, to) });
/** クリップを、別のスロットへ写す。 */
const copyClip = (held: Held, to: Slot): ScreenCommand => ({ type: "clip_copy", ...refs(held, to) });
const put = (way: Way, held: Held, to: Slot) => (way === "copy" ? copyClip(held, to) : moveClip(held, to));

/**
 * 離したときに送る Command。スロットの上でない・もとのスロットの上・置けないところなら null。離したところ (`seen`) が、
 * 見せていた行き先・置き方と違うときも null: 見せていないことは、しない。
 */
export function dropClip(project: Project, drag: ClipDrag, seen: Pointing): ScreenCommand | null {
  if (!isPointing(drag, seen)) return null;
  const landing = carryOf(project, drag, null, null)?.landing;
  return landing?.refusal === null ? put(drag.way, drag, landing.at) : null;
}

/**
 * ⌘V: 持っているクリップを、選んでいるスロットに置く。置けないところでも送る: 断る理由は、アプリが下の帯に出す。
 * 切り取ったクリップを、もとのスロットに置くなら、することがない。
 */
export function pasteClip(project: Project, lifted: Lifted | null, selected: Slot | null): ScreenCommand | null {
  const found = lifted && clipIn(project, lifted.clip);
  if (lifted === null || found === null || selected === null) return null;
  if (lifted.way === "move" && sameSlot(selected, lifted.from)) return null;
  // コピーしたクリップは、そのあと別のトラックへ動いているかもしれない。
  const from = { ...lifted.from, track: found.track.id };
  return put(lifted.way, { clip: lifted.clip, from }, selected);
}

/**
 * ⌘D: クリップを、下の最初の空いているスロットへ複製する。どこに入るかはアプリが決めるので、続けて押せば、その下へ増える。
 * クリップがもう無ければ、何も送らない。下に空きが無ければ、アプリが断る。
 */
export const duplicateClip =
  (id: ClipId): Intent =>
  (project) => {
    const found = clipIn(project, id);
    return found && { type: "clip_duplicate", track: { id: found.track.id }, scene: { clip: id } };
  };

/**
 * 通った依頼が、クリップを置いたスロット: 選択は、そこへついていく。移す・写す・複製する依頼でなければ null。
 * 複製の行き先は、答えの表示の中の、いちばん新しいクリップ (ID は、増えるだけ)。
 */
export function landedAt(request: Request | undefined, { project }: View): Slot | null {
  if (request?.op !== "dispatch") return null;
  const { command } = request;
  if (command.type === "clip_move" || command.type === "clip_copy") {
    const { to_track: track, to_scene: scene } = command;
    return typeof track === "number" || typeof scene === "number" ? null : { track: track.id, scene: scene.id };
  }
  if (command.type !== "clip_duplicate") return null;
  let newest: { clip: ClipId; at: Slot } | null = null;
  for (const track of project.tracks) {
    const clips = clipsOf(track);
    // 分からないスロットがあれば、いちばん新しいとは言えない: 選択は、動かさない。
    if (clips === null) return null;
    for (const [index, clip] of clips.entries()) {
      const scene = project.scenes[index];
      if (clip && scene && clip.id > (newest?.clip ?? 0))
        newest = { clip: clip.id, at: { track: track.id, scene: scene.id } };
    }
  }
  return newest?.at ?? null;
}
