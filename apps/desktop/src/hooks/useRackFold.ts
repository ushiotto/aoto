import { useState } from "react";
import { openByRule } from "../logic/racks";
import type { DeviceId, Rack, RackChainId } from "../types";
import { useBound } from "./useBound";
import type { Guest } from "./useGuest";

/** 選んで開いたチェーン (null なら、どれもたたんだ)。 */
interface Choice {
  open: RackChainId | null;
}

export interface RackFold {
  /** 開いているチェーン。どれもたたんであれば null。 */
  open: RackChainId | null;
  /** チェーンを開く (ほかはたたむ)。開いていれば、たたむ。 */
  toggle: (chain: RackChainId) => void;
  /** チェーンを開く。 */
  show: (chain: RackChainId) => void;
}

/**
 * ラックの、どのチェーンを開いているか。見せ方だけの状態で、欄を閉じるか、ラックかそのチェーンが消えれば忘れる。選んでいなければ、
 * `first` か、決まり ({@link openByRule}) のとおり。`opened` は、つまみの開いているデバイス。`guest` が入ってきたら、選んであっても、そのチェーンを開く。
 */
export function useRackFold(
  rack: Rack,
  opened: DeviceId | undefined,
  guest: Guest | null,
  first: RackChainId | null,
): RackFold {
  const [choice, choose] = useBound<Choice>((held) =>
    held.open === null || rack.chains.some(({ id }) => id === held.open) ? held : null,
  );
  const [greeted, setGreeted] = useState(guest);
  if (guest !== greeted) {
    setGreeted(guest);
    const lane = rack.chains.find(({ devices }) => guest !== null && devices.includes(guest.device));
    if (lane !== undefined) choose({ open: lane.id });
  }
  const [begun, begin] = useState(false);
  if (!begun) {
    begin(true);
    if (rack.chains.some(({ id }) => id === first)) choose({ open: first });
  }
  const open = choice === null ? openByRule(rack, opened) : choice.open;
  return {
    open,
    show: (chain) => {
      choose({ open: chain });
    },
    toggle: (chain) => {
      choose({ open: open === chain ? null : chain });
    },
  };
}
