import { useEffect, useEffectEvent, useState } from "react";
import { NO_AUDIO, seeStatus } from "../logic/audio";
import { whySilent } from "../logic/preview";
import { askedPart, leavingPart, partSaid, refusedPart, type AskedPart } from "../logic/sliceHear";
import { hearPart } from "../logic/sliceRequests";
import type { Asset, ClipId, FrameSpan, View } from "../types";
import type { SliceActions } from "./useSlices";

export interface SliceHearing {
  /** 鳴らせないわけ。鳴らせるなら null。 */
  why: string | null;
  /** 止まったわけ・断られたわけ。無ければ null。 */
  said: string | null;
  /** `part` を頭から鳴らす。鳴っていれば、そこへ移る。 */
  play: (part: FrameSpan) => void;
  /** この欄の頼んだ音が鳴っていれば、止める。 */
  stop: () => void;
}

/** 切れ目から次までを聞くこと。`open` でなくなったら (欄を閉じた、ほかのクリップを開いた)、鳴っているものを止める。 */
export function useSliceHear(
  { send, audio }: SliceActions["sound"],
  view: View,
  clip: ClipId,
  { source }: Asset,
  open: boolean,
): SliceHearing {
  const [asked, setAsked] = useState<AskedPart | null>(null);
  const preview = audio.status?.preview ?? null;
  const why = whySilent(audio.status, view);
  const start = async (part: FrameSpan) => {
    if (preview === null || why !== null) return;
    const own = askedPart(preview, { sha256: source.content.sha256, start: part.start }, asked, Date.now());
    setAsked(own);
    const refused = refusedPart(await send(() => hearPart(view, clip, part, own.over)));
    if (refused !== null) setAsked((now) => (now === own ? { ...own, why: refused } : now));
  };
  const stop = () => {
    if (asked?.why !== null) return;
    void send((answered) => {
      const known = { ...NO_AUDIO, status: audio.status };
      const told = answered?.audio?.status;
      const { status } = told === undefined ? known : seeStatus(known, told);
      return status === null ? null : leavingPart(status, asked);
    }, true);
  };
  const leave = useEffectEvent(stop);
  useEffect(
    () =>
      open
        ? () => {
            leave();
          }
        : undefined,
    [open],
  );
  return {
    why,
    said: partSaid(preview, asked),
    play: (part) => {
      void start(part);
    },
    stop,
  };
}
