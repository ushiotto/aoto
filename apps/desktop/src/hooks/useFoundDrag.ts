import {
  arrivalOf,
  droppedAt,
  foundOver,
  gripSound,
  isCarried,
  liveFound,
  padLanding,
  type Arrival,
  type FoundHold,
} from "../logic/foundDrag";
import type { PadLanding } from "../logic/foundPads";
import { chosenAt } from "../logic/soundChoice";
import type { SoundEntry, View } from "../types";
import type { Pointer } from "./usePointerHold";
import type { Session } from "./useSession";
import { useSlotDrag, type SlotDrag } from "./useSlotDrag";

/** 一覧の行に付けるもの。 */
export interface FoundGrip extends Pick<SlotDrag<FoundHold>, "handlers" | "wasDragged"> {
  /** 運んでいる音の場所。運んでいなければ null。 */
  carried: string | null;
  begin: (e: Pointer, sound: SoundEntry) => void;
  /** 運んでいる音が、ドラムのパッドの上にいるなら、そのマス。 */
  landing: PadLanding | null;
}

/**
 * 見つけた音を、一覧からスロットかドラムのパッドへ運ぶドラッグ (src/hooks/useSlotDrag.ts)。離すと、その音を選び、取り込む依頼を 1 つだけ送る:
 * ボタンと同じ `imports.start` を通る。運んでいるあいだは、何も送らず、何も鳴らさない。
 */
export function useFoundDrag(
  { sounds: { list, choose }, imports }: Pick<Session, "sounds" | "imports">,
  view: View,
): { arrival: Arrival | null; grip: FoundGrip } {
  const arrived = (hold: FoundHold | null) => arrivalOf(view.project, hold, imports.last?.busy === true);
  const { hold, begin, handlers, wasDragged } = useSlotDrag<FoundHold>({
    live: (held) => liveFound(held, view, list.sounds),
    over: foundOver,
    isDragging: isCarried,
    drop: (held, seen) => {
      const target = droppedAt(arrived(held), seen);
      if (target === null) return;
      // 結果は、選んだ音の下に出る。
      const chosen = chosenAt(
        list,
        list.sounds.findIndex(({ path }) => path === held.sound.path),
      );
      if (chosen !== null) choose(chosen);
      imports.start(view, held.sound, target);
    },
  });
  const arrival = arrived(hold);
  return {
    arrival,
    grip: {
      carried: hold !== null && isCarried(hold) ? hold.sound.path : null,
      begin: (e, sound) => {
        begin(e, (point) => gripSound(sound, view.document, point));
      },
      handlers,
      wasDragged,
      landing: padLanding(arrival),
    },
  };
}
