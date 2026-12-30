// キーを押したときの「フォーカスの状況」を決める。DOM に依存しない (要素から読んだ属性を受け取る)。
//
// 部品は、自分がどの場所か・何を引き受けるかを、属性で宣言するだけ (キーのリスナーは持たない):
//
// - 場所: `<main {...keyArea("grid")}>`。その中にフォーカスがあるあいだ、その場所のキーが効く。
// - ノート: `<button {...keyNote(note.id)}>`。フォーカスのあるノートを、矢印と Delete の対象にする。
// - Space を渡す: `<button {...keyPlays}>`。その上の Space は、ボタンを押さず、曲の再生と停止になる (Enter は、押すまま)。
// - やめる・確定する・書き換えを始める: src/hooks/useKeyTarget.ts が返す属性を付ける。
import { PARAMETERS } from "../parameters";
import type { NoteId, PadId, RackId } from "../types";
import { CLIP_KNOBS, type KnobParam } from "./chain";
import type { Area, Field, Focus } from "./keyPress";
import type { PickedPoints } from "./lanePicked";
import type { LfoPart } from "./lfo";
import { LOCAL_OPS, type LocalOp } from "./localOp";
import { padKey, parseOwner, rackKey, type Owner } from "./owner";
import type { NoteChoice } from "./noteChoice";
import type { SeenMarker } from "./warpCommands";

export const AREA_ATTRIBUTE = "data-key-area";
export const NOTE_ATTRIBUTE = "data-key-note";
export const OWNER_ATTRIBUTE = "data-key-owner";
const PLAYS_ATTRIBUTE = "data-key-plays";
const PARAMS_ATTRIBUTE = "data-key-params";
const TARGET_ATTRIBUTE = "data-key-target";

type Declarable = Exclude<Area, "global">;

/** その要素の中を、キーの効く場所 `area` として宣言する属性。 */
export const keyArea = (area: Declarable): { [AREA_ATTRIBUTE]: Declarable } => ({ [AREA_ATTRIBUTE]: area });

/** その要素が、ノート `note` であることを宣言する属性。 */
export const keyNote = (note: NoteId): { [NOTE_ATTRIBUTE]: string } => ({ [NOTE_ATTRIBUTE]: String(note) });

/** 選んで聞くもの (ノート) を表すボタンだと宣言する属性: 選んだまま、Space で曲を鳴らせる。 */
export const keyPlays: Readonly<Record<string, string>> = { [PLAYS_ATTRIBUTE]: "" };

/** その要素の中が、つまみの持ち主 (デバイスかセンド) `owner` であることを宣言する属性。 */
export const keyOwner = (owner: Owner): { [OWNER_ATTRIBUTE]: string } => ({ [OWNER_ATTRIBUTE]: String(owner) });

/** その要素の中が、ドラムのパッド `pad` であることを宣言する属性。 */
export const keyPad = (pad: PadId) => keyOwner(padKey(pad));

/** その要素の中が、ラック `rack` の見出しであることを宣言する属性。 */
export const keyRack = (rack: RackId) => keyOwner(rackKey(rack));

/** その要素が、`params` のつまみであることを宣言する属性 (左右の矢印で動くもの、上下で動くもの)。 */
export const keyParams = (...params: readonly KnobParam[]): { [PARAMS_ATTRIBUTE]: string } => ({
  [PARAMS_ATTRIBUTE]: params.join(" "),
});

/** その要素 (と中身) が、宣言 `id` の操作を引き受けることを示す属性 (src/hooks/useKeyTarget.ts が付ける)。 */
export const keyTarget = (id: string): { [TARGET_ATTRIBUTE]: string } => ({ [TARGET_ATTRIBUTE]: id });

/** フォーカスのある要素か、その外側の要素 1 つから読んだもの。 */
export interface Seen {
  /** 小文字のタグ名。 */
  tag: string;
  /** `input` の `type` (無ければ null)。 */
  type: string | null;
  /** 自分で宣言した contenteditable (`true` / `false`)。宣言していなければ (外側に従う) null。 */
  editable: boolean | null;
  area: string | null;
  note: string | null;
  owner?: string | null;
  params?: string | null;
  plays?: string | null;
  target: string | null;
}

/** 要素から読むもの (DOM の `Element` が、そのまま当てはまる)。 */
export interface Readable {
  tagName: string;
  getAttribute: (name: string) => string | null;
  parentElement: Readable | null;
}

/** contenteditable の値。`inherit` や知らない値は、宣言していないのと同じ。 */
const EDITABLE: ReadonlyMap<string, boolean> = new Map([
  ["", true],
  ["true", true],
  ["plaintext-only", true],
  ["false", false],
]);

/** 要素と、その外側の要素を、内側から順に読む。 */
export function seenFrom(element: Readable | null): Seen[] {
  const path: Seen[] = [];
  for (let at = element; at !== null; at = at.parentElement) {
    const editable = at.getAttribute("contenteditable");
    path.push({
      tag: at.tagName.toLowerCase(),
      type: at.getAttribute("type"),
      editable: editable === null ? null : (EDITABLE.get(editable.toLowerCase()) ?? null),
      area: at.getAttribute(AREA_ATTRIBUTE),
      note: at.getAttribute(NOTE_ATTRIBUTE),
      owner: at.getAttribute(OWNER_ATTRIBUTE),
      params: at.getAttribute(PARAMS_ATTRIBUTE),
      plays: at.getAttribute(PLAYS_ATTRIBUTE),
      target: at.getAttribute(TARGET_ATTRIBUTE),
    });
  }
  return path;
}

/** 押すだけの `input` (文字を打たない)。 */
const PRESSED_INPUTS = new Set(["button", "submit", "reset", "checkbox", "radio", "image", "file", "color"]);

/**
 * フォーカスのある要素 (`path` の先頭) が、自分でキーを使う要素か。編集できる欄の中かは、いちばん近い宣言で決まる:
 * 欄の中のフォーカスできる子 (リンク、メンション) でも、打った文字は欄に入る。
 */
export function fieldOf(path: readonly Seen[]): Field {
  const [seen] = path;
  if (seen === undefined) return null;
  if (seen.tag === "select") return "select";
  const editable = path.find((at) => at.editable !== null)?.editable;
  if (editable === true || seen.tag === "textarea") return "text";
  if (seen.tag === "input") return PRESSED_INPUTS.has(seen.type ?? "text") ? "button" : "text";
  return seen.tag === "button" || seen.tag === "a" || seen.tag === "summary" ? "button" : null;
}

const isArea = (name: string | null): name is Declarable =>
  name === "grid" ||
  name === "track" ||
  name === "scene" ||
  name === "song" ||
  name === "roll" ||
  name === "velocity" ||
  name === "clip" ||
  name === "lane" ||
  name === "line" ||
  name === "warp" ||
  name === "slice" ||
  name === "browser" ||
  name === "pads" ||
  name === "lfo" ||
  name === "chain" ||
  name === "dialog";

/** つまみになりうる値のすべて。 */
const KNOB_PARAMS: readonly KnobParam[] = [
  ...PARAMETERS.map((parameter) => parameter.id),
  "level_db",
  "share",
  ...CLIP_KNOBS,
];

/** 属性に書かれた ID。書かれていない・数でなければ null。 */
const idIn = (values: readonly (string | null | undefined)[]): number | null => {
  const found = values.find((value) => typeof value === "string");
  return typeof found === "string" && /^\d+$/u.test(found) ? Number(found) : null;
};

/** 部品が引き受ける操作と、その中身。`interrupted` は、ダイアログが出たとき (ドラッグは、そこでやめる)。 */
export interface LocalHandlers extends Partial<Record<LocalOp | "interrupted", () => void>> {
  /** Option を押した・放した (途中のドラッグが、移すと写すを替える)。操作ではないので、表には載らない。 */
  option?: (held: boolean) => void;
  /** この部品の中で、キーが押された (変換中のものも)。`held` は、押しっぱなしの繰り返し。操作ではないので、表には載らない。 */
  pressed?: (key: string, held: boolean) => void;
  /** 選んでいるエンベロープの点。点を動かすキーは、これを動かす。 */
  picked?: () => PickedPoints | null;
  /** 選んでいるワープのマーカー。消すキーは、これを消す。 */
  marker?: () => SeenMarker | null;
  /** 選んでいるノート。中にフォーカスがあるあいだ、ノートのキーは、これに効く。 */
  notes?: () => NoteChoice | null;
  /** いまのそろえ方。 */
  quantizing?: () => Focus["quantizing"];
  /** ノートのキーが、選択を替える口。 */
  choose?: Focus["choose"];
  /** 矢印で動かす、LFO の値。 */
  lfo?: () => LfoPart;
}

/** 宣言したのが何か: 途中のドラッグ、ダイアログ、そのほかの部品 (開いている欄、書きかけの名前)。 */
export type TargetRole = "part" | "drag" | "dialog";

/** 部品が宣言した操作の置き場。 */
export interface KeyTargets {
  /** 宣言する。戻り値を呼ぶと、取り下げる。 */
  declare: (id: string, handlers: () => LocalHandlers, role?: TargetRole) => () => void;
  /**
   * `path` (フォーカスのある要素から外側への、宣言の `id`) の上で、`op` を引き受ける中身。内側が先。
   * 「やめる」だけは、途中のドラッグが、`path` の上のものよりも先に引き受ける (押したままの手を、欄が閉じたあとに
   * 残さない)。`path` の上のどれも引き受けなければ、いちばん新しく宣言されたものが引き受ける (開いている欄は、
   * フォーカスがどこにあっても、Escape で閉じられる)。
   *
   * `modal` (ダイアログが出ている) なら、ダイアログ自身と、`path` の上でその中にある部品 (打つ欄) の宣言だけを見る。どれも引き受けなければ、うしろの
   * 部品へは渡さず、null。
   */
  handlerFor: (op: LocalOp, path: readonly string[], modal?: boolean) => (() => void) | null;
  /** `path` の上で、いま引き受けられる操作。 */
  offered: (path: readonly string[], modal?: boolean) => LocalOp[];
  /** 宣言 `id` の部品が選んでいる点。 */
  pickedIn: (id: string | null) => PickedPoints | null;
  /** 宣言 `id` の部品が選んでいる、ワープのマーカー。 */
  markerIn: (id: string | null) => SeenMarker | null;
  /** `path` の上の部品が選んでいるノート。 */
  notesIn: (path: readonly string[]) => Pick<Focus, "notes" | "choose" | "quantizing">;
  /** 宣言 `id` の部品が動かす、LFO の値。 */
  lfoIn: (id: string | null) => LfoPart | null;
  /** ダイアログが出た。途中のもの (ドラッグ) に、やめさせる。 */
  interrupt: () => void;
  /** Option を押した・放した。聞いている部品すべてに知らせる。 */
  option: (held: boolean) => void;
  /** `path` の上の部品に、押されたキーを知らせる。 */
  pressed: (key: string, path: readonly string[], held?: boolean) => void;
}

export function createKeyTargets(): KeyTargets {
  /** 宣言した順 (新しいものが後ろ)。 */
  const declared: { id: string; handlers: () => LocalHandlers; role: TargetRole }[] = [];
  const declaredAs = (id: string | null) => declared.find((entry) => entry.id === id)?.handlers();
  const handlerFor = (op: LocalOp, path: readonly string[], modal = false) => {
    const isInDialog = declared.some(({ id, role }) => role === "dialog" && path.includes(id));
    const within = declared.filter(
      ({ id, role }) => !modal || role === "dialog" || (isInDialog && path.includes(id) && role === "part"),
    );
    const cancels = op === "cancel" ? within.filter((entry) => entry.handlers().cancel !== undefined) : [];
    const drag = cancels.findLast((entry) => entry.role === "drag");
    if (drag !== undefined) return drag.handlers().cancel ?? null;
    const onPath = path
      .map((id) => within.find((entry) => entry.id === id)?.handlers()[op])
      .find((handler) => handler !== undefined);
    return onPath ?? cancels.at(-1)?.handlers().cancel ?? null;
  };
  return {
    declare(id, handlers, role = "part") {
      const entry = { id, handlers, role };
      declared.push(entry);
      return () => {
        const at = declared.indexOf(entry);
        if (at !== -1) declared.splice(at, 1);
      };
    },
    handlerFor,
    offered: (path, modal) => LOCAL_OPS.filter((op) => handlerFor(op, path, modal) !== null),
    pickedIn: (id) => declaredAs(id)?.picked?.() ?? null,
    markerIn: (id) => declaredAs(id)?.marker?.() ?? null,
    notesIn(path) {
      const own = path.map((id) => declaredAs(id)).find((handlers) => handlers?.notes !== undefined);
      return { notes: own?.notes?.() ?? null, choose: own?.choose, quantizing: own?.quantizing?.() };
    },
    lfoIn: (id) => declaredAs(id)?.lfo?.() ?? null,
    interrupt() {
      for (const { handlers } of declared.slice()) handlers().interrupted?.();
    },
    option(held) {
      for (const { handlers } of declared.slice()) handlers().option?.(held);
    },
    pressed(key, path, held = false) {
      for (const id of path) declaredAs(id)?.pressed?.(key, held);
    },
  };
}

/** `path` の上の宣言の `id` (内側が先)。 */
export const targetsOn = (path: readonly Seen[]): string[] =>
  path.flatMap((seen) => (seen.target === null ? [] : [seen.target]));

/**
 * フォーカスの状況。`path` は、フォーカスのある要素から外側へ読んだもの ({@link seenFrom})。
 * `modal` は、ダイアログが出ているか: 出ているあいだは、フォーカスがどこにあっても、場所は「ダイアログ」
 * (うしろの画面のキーは、どれも効かない)。
 */
export function focusOf(
  path: readonly Seen[],
  modal: boolean,
  targets: Pick<KeyTargets, "offered" | "pickedIn" | "markerIn" | "notesIn" | "lfoIn">,
): Focus {
  const area = path.map((seen) => seen.area).find((name) => isArea(name));
  const params = (path[0]?.params ?? "").split(" ");
  return {
    area: modal ? "dialog" : (area ?? "global"),
    field: fieldOf(path),
    note: idIn(path.map((seen) => seen.note)),
    plays: typeof path[0]?.plays === "string",
    owner: parseOwner(path.map((seen) => seen.owner).find((owner) => typeof owner === "string") ?? ""),
    params: KNOB_PARAMS.filter((id) => params.includes(id)).toSorted((a, b) => params.indexOf(a) - params.indexOf(b)),
    picked: targets.pickedIn(path[0]?.target ?? null),
    marker: targets.markerIn(path[0]?.target ?? null),
    ...targets.notesIn(targetsOn(path)),
    lfo: targets.lfoIn(path[0]?.target ?? null),
    local: targets.offered(targetsOn(path), modal),
  };
}

/** ダイアログの中で、フォーカスを次 (前) のボタンへ動かしたときの位置。端からは、反対の端へ回る。 */
export function cycle(count: number, current: number, step: 1 | -1): number {
  if (count <= 0) return -1;
  if (current < 0) return step === 1 ? 0 : count - 1;
  return (current + step + count) % count;
}
