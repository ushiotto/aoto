// ノートを写す・貼る。写したもの (この窓の中だけに持つ、値の並び) と、写す依頼の答えから、足されたノートを知ること。DOM に依存しない。
import type { ClipId, NewNote, Note, NoteId, Project, View } from "../types";
import type { SentCommand } from "./action";
import { contentOf, notesOf } from "./clips";
import { sameNote } from "./rollDrag";

/** 計算と受け渡しの丸めでしかない差 (拍)。 */
const TINY = 1e-9;

/** 写したもの: ノートの値と、その広がり。ID では持たない: もとのノートが消えても・変わっても、写したときのものを貼る。 */
export interface CopiedNotes {
  notes: readonly NewNote[];
  /** 続けて貼るときの間隔 (拍)。 */
  span: number;
}

/**
 * ノートの広がり: いちばん前の始まりから、いちばん後ろの終わりまで。1 拍単位に切り上げる (3.75 拍で終わる 1 小節が、4 拍ごとに並ぶ)。
 * 3 連符の足し算の丸めで、1 拍余分に延びないように、ごく小さな端は見ない。
 */
export function spanOf(notes: readonly Pick<Note, "start" | "length">[]): number {
  const first = Math.min(...notes.map(({ start }) => start));
  const last = Math.max(...notes.map(({ start, length }) => start + length));
  return Math.max(1, Math.ceil(last - first - TINY));
}

/** ノートの値だけ (ID は除く)。`beats` と `semitones` だけずらす。 */
const valueOf = ({ pitch, start, length, velocity }: NewNote, beats = 0, semitones = 0): NewNote => ({
  pitch: pitch + semitones,
  start: start + beats,
  length,
  velocity,
});
export const copiedFrom = (notes: readonly Note[]): CopiedNotes => ({
  notes: notes.map((note) => valueOf(note)),
  span: spanOf(notes),
});

/** 写すところ・貼るところ: どの文書の、どのクリップか (クリップの ID は、文書が違えば重なる)。 */
export type Place = string;
export const placeOf = ({ document }: Pick<View, "document">, clip: ClipId): Place => `${document} ${clip}`;

export interface NoteClipboard {
  /** `at` のノートを写して持つ。`at` には、もとのノートの上に貼らないように、1 つめから後ろへずらす。切り取ったなら、もとの場所から。 */
  take: (copied: CopiedNotes, at: Place, isCut: boolean) => void;
  /** 切り取れなかった: `copied` をまだ持っていれば、写しただけにする。 */
  uncut: (copied: CopiedNotes, at: Place) => void;
  /** `at` に、次に貼るもの。何も持っていなければ null。 */
  next: (at: Place) => readonly NewNote[] | null;
  /** `at` に、いま 1 度貼った。戻り値を呼ぶと、貼らなかったことにする。 */
  pasted: (at: Place) => () => void;
}

export function createNoteClipboard(): NoteClipboard {
  let held: CopiedNotes | null = null;
  /** クリップごとの、貼った数 (写したクリップでは、もとのものも数える)。 */
  let times = new Map<Place, number>();
  return {
    take(copied, at, isCut) {
      held = copied;
      times = new Map(isCut ? [] : [[at, 1]]);
    },
    uncut(copied, at) {
      if (held === copied) times.set(at, (times.get(at) ?? 0) + 1);
    },
    next(at) {
      if (held === null) return null;
      const by = held.span * (times.get(at) ?? 0);
      return held.notes.map((note) => valueOf(note, by));
    },
    pasted(at) {
      const own = times;
      own.set(at, (own.get(at) ?? 0) + 1);
      return () => {
        own.set(at, (own.get(at) ?? 1) - 1);
      };
    },
  };
}

/** `before` のときに `command` が足すはずのノート。ノートを足す Command でなければ空。 */
function addedBy(command: SentCommand, before: readonly Note[]): readonly NewNote[] {
  if (command.type === "notes_add") return command.notes;
  if (command.type !== "notes_copy") return [];
  const named = new Set(command.notes.flatMap((ref) => ("id" in ref ? [ref.id] : [])));
  const { beats, pitch } = command;
  return before.filter(({ id }) => named.has(id)).map((note) => valueOf(note, beats, pitch));
}

type Made = readonly NoteId[] | "none" | "unknown";

/** 頼んだとおりのノートか。小数は、アプリへ渡すときに、いちばん下の桁が変わることがある (3 連符の場所)。 */
const isLike = (note: NewNote, asked: NewNote): boolean =>
  note.pitch === asked.pitch &&
  note.velocity === asked.velocity &&
  Math.abs(note.start - asked.start) < TINY &&
  Math.abs(note.length - asked.length) < TINY;

/** 押したばかりの、写す依頼 1 つ。足されるノートは、答えが届くまで分からない。 */
export interface Coming {
  /** 依頼を、中身が `project` のときに送った。 */
  sent: (project: Project, command: SentCommand) => void;
  /** その答えが届いた。 */
  passed: (view: View) => void;
  /** 通らなかった (送らなかった)。 */
  refused: () => void;
  /**
   * 足されたノート。`"waiting"` は、まだ答えがない。`"none"` は、通らなかった。`"unknown"` は、増えたものが、頼んだものだけだと言えない。
   *
   * `project` は、続きの依頼を作る元の中身: 自分の依頼が通ったすぐあとのものなら、答えを知らされる前でも、そこから分かる。
   */
  notes: (project?: Project) => Made | "waiting";
}

/**
 * 足されたノートは、送る前の並びのうしろに、頼んだものだけが、頼んだ順に増えているときにだけ分かる。CLI が先に足したもの・変えたものが
 * 混じっていたら、分からないことにする: 違うノートを選ぶより、何も選ばないほうがよい。
 */
export function createComing(clip: ClipId): Coming {
  let asked: { before: readonly Note[]; added: readonly NewNote[] } | null = null;
  let settled: Made | null = null;
  const madeIn = (project: Project): readonly NoteId[] | "unknown" => {
    const content = contentOf(project, clip);
    if (asked === null || content === null) return "unknown";
    const { before, added } = asked;
    const now = notesOf(content);
    const made = now.slice(before.length);
    const isOwn =
      now.length === before.length + added.length &&
      before.every((note, at) => now[at] !== undefined && sameNote(note, now[at])) &&
      made.every((note, at) => added[at] !== undefined && isLike(note, added[at]));
    return isOwn && made.length > 0 ? made.map(({ id }) => id) : "unknown";
  };
  return {
    sent(project, command) {
      const content = contentOf(project, clip);
      const before = content === null ? [] : notesOf(content);
      asked = { before, added: addedBy(command, before) };
    },
    passed(view) {
      settled = madeIn(view.project);
    },
    refused() {
      settled = "none";
    },
    notes: (project) => settled ?? (project === undefined ? "waiting" : madeIn(project)),
  };
}
