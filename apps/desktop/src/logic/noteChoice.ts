// ピアノロールで選んでいるノート。画面だけの状態で、プロジェクトにも Undo にも入らない。DOM に依存しない。
import type { ClipId, Note, NoteId } from "../types";

/**
 * 選んでいるノート。1 つのクリップの中のものだけで、空にはならない (無ければ null)。選び直すと、いつも別のものになる: 矢印で続けて動かしたものは、
 * 同じ選択のあいだだけ Undo の 1 段にまとまる (src/logic/action.ts の `Steps`)。
 */
export interface NoteChoice {
  clip: ClipId;
  notes: ReadonlySet<NoteId>;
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

/** いまのクリップに残っているもの。消えたノートは外れ、Undo で同じ ID のまま戻っても、選ばれない。減っていなければ、同じもの。 */
export function liveChoice(held: NoteChoice, clip: Holder): NoteChoice | null {
  if (held.clip !== clip.id) return null;
  const left = clip.notes.filter(({ id }) => held.notes.has(id));
  return left.length === held.notes.size
    ? held
    : choiceOf(
        clip.id,
        left.map(({ id }) => id),
      );
}

export const isChosen = (choice: NoteChoice | null, note: NoteId): boolean => choice?.notes.has(note) === true;

/** `note` だけを選ぶ。もうそれだけを選んでいれば、同じもの。 */
export const onlyNote = (choice: NoteChoice | null, clip: ClipId, note: NoteId): NoteChoice =>
  choice?.clip === clip && choice.notes.size === 1 && choice.notes.has(note)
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
  choice === null ? "" : `${choice.notes.size} 個を選択`;
