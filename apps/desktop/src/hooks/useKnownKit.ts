import { useState } from "react";
import type { Action } from "../logic/action";
import { kitShown, unreadKit, type ShownKit } from "../logic/kitShown";
import type { Track, View } from "../types";

/** パッドのマス目に出すものと、そこでの操作の口。 */
export interface KnownKit extends ShownKit {
  run: (action: Action) => void;
}

/**
 * ドラムのトラック `track` の、パッドの分かっている表示。分からなくなったら、前に出していたもののまま (`busy`): 閉じると、選んでいるマスも、
 * フォーカスも、打ちかけもなくなる。そのあいだの操作は送らず、わけを言う。初めから分からなければ null。
 */
export function useKnownKit(view: View, track: Track, run: (action: Action) => void): KnownKit | null {
  const [before, setBefore] = useState<ShownKit | null>(null);
  const kit = kitShown(view, track, before);
  // 描いている途中で覚え直す: 描き直すのはここだけで、マス目は 1 度しか描かない。
  if (kit?.busy === false && before?.view !== view) setBefore(kit);
  if (kit === null) return null;
  const refuse = (action: Action) => {
    run(unreadKit(action));
  };
  return { ...kit, run: kit.busy ? refuse : run };
}
