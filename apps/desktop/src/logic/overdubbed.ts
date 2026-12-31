// 重ねて録っているクリップに、弾き終えたノート。アプリからの知らせ (`overdub_changed`) を集める。文書には、まだない。
// React にも Tauri にも依存しない。どこに入るかを決めるのはアプリで、画面は、届いたものを出すだけ。
import type { ClipId, NewNote, OverdubChange, View } from "../types";

/** 届いたノート 1 つ。`name` は、届いた順の番号 (増えても変わらない)。 */
export interface OverdubbedNote {
  name: number;
  note: NewNote;
}

/** ここまでに届いたもの。 */
export interface Overdubbed extends Pick<OverdubChange, "document" | "take" | "clip" | "number"> {
  notes: readonly OverdubbedNote[];
}

const NONE: readonly OverdubbedNote[] = [];
const named = (notes: readonly NewNote[], from: number) => notes.map((note, at) => ({ name: from + at, note }));

/** 知らせ `change` のあとの、集めたもの。`missed` なら、あいだの知らせが届いていない: 全体を頼み直す (届くまでは、前のまま)。 */
export function hearOverdubbed(
  held: Overdubbed | null,
  change: OverdubChange,
): { held: Overdubbed | null; missed: boolean } {
  const { document, take, clip, number, whole, notes } = change;
  if (whole) return { held: { document, take, clip, number, notes: named(notes, 0) }, missed: false };
  if (held?.document !== document || held.take !== take) return { held: null, missed: true };
  if (number <= held.number) return { held, missed: false };
  if (number > held.number + 1) return { held, missed: true };
  return { held: { ...held, number, notes: [...held.notes, ...named(notes, held.notes.length)] }, missed: false };
}

/** クリップ `clip` に出すもの。`view` が録っていると言っている録音のものだけ: 終えたあとは、文書のノートになっている。 */
export function overdubbedIn(
  { document, note_recording: live }: View,
  held: Overdubbed | null,
  clip: ClipId,
): readonly OverdubbedNote[] {
  if (held === null || live === undefined) return NONE;
  return held.document === document && held.take === live.take && held.clip === clip ? held.notes : NONE;
}
