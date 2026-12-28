// ピアノロールで選んでいるノート。画面だけの状態で、プロジェクトにも Undo にも入らない。DOM に依存しない。
import type { ClipId, Note, NoteId, Project } from "../types";
import type { Coming } from "./noteCopies";

/**
 * 選んでいるノート。1 つのクリップの中のものだけで、空になるのは、貼ったノートを待つあいだだけ (無ければ null)。選び直すと、いつも別の
 * ものになる: 矢印で続けて動かしたものは、同じ選択のあいだだけ Undo の 1 段にまとまる (src/logic/action.ts の `Steps`)。
 */
export interface NoteChoice {
  clip: ClipId;
  notes: ReadonlySet<NoteId>;
  /** 写したものが届いたら、それを選ぶ。それまでは、もとのノートに印が付いたまま。 */
  coming?: { made: Coming; before: NoteChoice | null };
}

/** 選べるものの並び。 */
interface Holder {
  id: ClipId;
  notes: readonly Note[];
}

/** `ids` を選ぶ。1 つも無ければ null。 */
export const choiceOf = (clip: ClipId, ids: Iterable<NoteId>): NoteChoice | null => {
  const notes = new Set(ids);
  return notes.size === 0 ? null : { clip, notes };
};

/** 写したノート `made` が届いたら、それを選ぶ。通らなければ、`before` のまま。 */
export const awaiting = (before: NoteChoice | null, clip: ClipId, made: Coming): NoteChoice => ({
  clip,
  notes: before?.clip === clip ? before.notes : new Set(),
  coming: { made, before },
});

/**
 * 操作の効く選択。写したものを待っているなら、写したもの: 続けて押した ⌘D や矢印は、もとのノートではなく、いま写したものに効く。`project` は、
 * 依頼を作る元の中身。写したものがどれか分からなければ null。
 */
export function actingOn(choice: NoteChoice | null, project?: Project): NoteChoice | null {
  if (choice?.coming === undefined) return choice;
  const { made, before } = choice.coming;
  const notes = made.notes(project);
  if (notes === "unknown" || notes === "waiting") return null;
  return notes === "none" ? actingOn(before, project) : choiceOf(choice.clip, notes);
}

/** 答えの届いた選択: 写したものか、通らなかったなら、もとの選択。写したものがどれか分からなければ、何も選ばない。待っているなら、そのまま。 */
export function settledChoice(choice: NoteChoice | null): NoteChoice | null {
  if (choice?.coming === undefined) return choice;
  const { made, before } = choice.coming;
  const notes = made.notes();
  if (notes === "waiting") return choice;
  if (notes === "none") return settledChoice(before);
  return notes === "unknown" ? null : choiceOf(choice.clip, notes);
}

/** 写したものを待つのをやめて、いま印の付いているものを選ぶ (掴んだ)。 */
export const asMarked = (choice: NoteChoice | null): NoteChoice | null =>
  choice?.coming === undefined ? choice : choiceOf(choice.clip, choice.notes);

/** いまのクリップに残っているもの。消えたノートは外れ、Undo で同じ ID のまま戻っても、選ばれない。減っていなければ、同じもの。 */
export function liveChoice(held: NoteChoice, clip: Holder): NoteChoice | null {
  if (held.clip !== clip.id) return null;
  const left = clip.notes.filter(({ id }) => held.notes.has(id));
  const ids = left.map(({ id }) => id);
  const { coming } = held;
  if (coming === undefined) return left.length === held.notes.size ? held : choiceOf(clip.id, ids);
  // 写したものを待つのは、もとのノートが消えても続ける (切り取ってすぐ貼った)。
  const before = coming.before && liveChoice(coming.before, clip);
  return left.length === held.notes.size && before === coming.before
    ? held
    : { clip: clip.id, notes: new Set(ids), coming: { ...coming, before } };
}

export const isChosen = (choice: NoteChoice | null, note: NoteId): boolean => choice?.notes.has(note) === true;

/** `note` だけを選ぶ。もうそれだけを選んでいれば、同じもの。 */
export const onlyNote = (choice: NoteChoice | null, clip: ClipId, note: NoteId): NoteChoice =>
  choice?.clip === clip && choice.coming === undefined && choice.notes.size === 1 && choice.notes.has(note)
    ? choice
    : { clip, notes: new Set([note]) };

/** `note` を足す。もう選んでいれば、外す。 */
export function toggledNote(choice: NoteChoice | null, clip: ClipId, note: NoteId): NoteChoice | null {
  const held = choice?.clip === clip ? choice.notes : new Set<NoteId>();
  return choiceOf(clip, held.has(note) ? [...held].filter((id) => id !== note) : [...held, note]);
}

/** クリップのノートすべて (表示範囲の外のものも)。 */
export const everyNote = (clip: Holder): NoteChoice | null =>
  choiceOf(
    clip.id,
    clip.notes.map(({ id }) => id),
  );

/** 選んでいるノート。クリップの並びの順。 */
export const chosenIn = (notes: readonly Note[], choice: NoteChoice | null): readonly Note[] =>
  choice === null ? [] : notes.filter(({ id }) => choice.notes.has(id));

/** 帯に出し、読み上げる文字。 */
export const chosenText = (choice: NoteChoice | null): string =>
  choice === null || choice.notes.size === 0 ? "" : `${choice.notes.size} 個を選択`;
