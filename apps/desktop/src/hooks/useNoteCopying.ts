import type { Alone } from "../logic/action";
import { addingNotes } from "../logic/noteAdding";
import { copiesOf, type Drag } from "../logic/rollDrag";
import type { ClipId, Note } from "../types";
import { useBound } from "./useBound";
import type { NoteHand } from "./useNoteChoice";

/** 写しの絵 1 つ。ID はまだ無いので、`name` で見分ける。 */
export interface NoteCopy {
  name: string;
  note: Note;
}

interface Asked {
  serial: number;
  notes: readonly Note[];
}
interface Waiting {
  clip: ClipId;
  /** 頼んだ順の、答えを待っている写し。 */
  sent: readonly Asked[];
}

const drawn = (serial: number | "held", notes: readonly Note[]): readonly NoteCopy[] =>
  notes.map((note) => ({ name: `${serial}:${note.id}`, note }));

interface NoteCopying {
  /** 描く写し: 掴んで動かしているところと、離して答えを待っているところ。 */
  copies: (drag: Drag | null) => readonly NoteCopy[];
  /** `last` で離した写しを足す `alone` に、答えが届くまで描くことと、足されたノートを選ぶことを添える。 */
  drop: (last: Drag, alone: Alone) => Alone;
}

/** Option を押したドラッグの写し。答えが届くまでは絵だけで、ノートの並びには入れない: 押せない。通っていれば、ノートになって届く。 */
export function useNoteCopying(clip: ClipId, { chooser }: NoteHand): NoteCopying {
  const [held, setHeld] = useBound<Waiting>((own) => (own.clip === clip ? own : null));
  const sent = held?.sent ?? [];
  return {
    copies: (drag) => [...sent.flatMap(({ serial, notes }) => drawn(serial, notes)), ...drawn("held", copiesOf(drag))],
    drop({ to }, { alone }) {
      const one: Asked = { serial: (sent.at(-1)?.serial ?? 0) + 1, notes: to };
      const adding = addingNotes(chooser, clip, alone);
      const settle = () => {
        setHeld((own) => {
          const left = own?.sent.filter((other) => other !== one) ?? [];
          return left.length === 0 ? null : { clip, sent: left };
        });
      };
      return {
        ...adding,
        asked: () => {
          setHeld((own) => ({ clip, sent: [...(own?.sent ?? []), one] }));
          adding.asked?.();
        },
        passed: (view) => {
          settle();
          adding.passed?.(view);
        },
        refused: (wasSent) => {
          settle();
          adding.refused?.(wasSent);
        },
      };
    },
  };
}
