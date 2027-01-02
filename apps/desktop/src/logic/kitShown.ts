// パッドのマス目に、どの表示を出すか。DOM に依存しない。
import type { Track, View } from "../types";
import { endsOf, type Action, type Explained } from "./action";
import { PADS_UNREAD } from "./foundPads";
import { isKit, type Kit } from "./pads";

/** マス目に出しているもの。 */
export interface ShownKit {
  view: View;
  track: Kit;
  /** いまのパッドが分かるのを待っていて、出しているのは前のもの。 */
  busy: boolean;
}

/** `track` のパッドが分かれば、いまの表示。分からなければ、同じ文書の同じトラックの、前に出していた `before`。それも無ければ null。 */
export function kitShown(view: View, track: Track, before: ShownKit | null): ShownKit | null {
  if (isKit(track)) return { view, track, busy: false };
  const isSame = before?.view.document === view.document && before.track.id === track.id;
  return isSame ? { ...before, busy: true } : null;
}

/** 前のマス目の上でした操作 `action` の代わり: いまのパッドを見ていないので、送らずに、わけを言う。待っている欄には、通らなかったと知らせる。 */
export function unreadKit(action: Action): Explained {
  // 行く末だけを写す。`action` そのものを広げると、送る Command まで付いてくる。
  const { asked, passed, refused } = endsOf(action);
  return {
    ...(asked && { asked }),
    ...(passed && { passed }),
    ...(refused && { refused }),
    explained: () => null,
    refusal: () => `${PADS_UNREAD}。何もしていません`,
  };
}
