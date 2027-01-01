import { useEffect, useState } from "react";
import { read } from "../api";
import { createTempoAsker, tempoKey, type TempoAnswer, type TempoWish } from "../logic/clipTempo";
import type { SoundClip } from "../logic/clips";
import type { WarpAt } from "../logic/warpCommands";
import { stateOf } from "../logic/sampleState";
import type { AssetId, ClipTempo, View } from "../types";

export interface HeardClip {
  /** どのクリップの、どの姿のものか。 */
  wish: TempoWish;
  tempo: ClipTempo | null;
}

/** 開いているクリップの音の、推定したテンポ。読み込みが済むまでと、答えが届くまでは null。 */
export function useClipTempo(view: View, at: WarpAt, clip: SoundClip, asset: AssetId): HeardClip {
  const [answer, setAnswer] = useState<TempoAnswer | null>(null);
  const [want] = useState(() =>
    createTempoAsker(async ({ track, clip: id }) => {
      const reading = await read({ op: "clip_tempo", track: { id: track }, scene: { clip: id } });
      return reading?.clip_tempo ?? null;
    }, setAnswer),
  );
  const ready = stateOf(view, asset)?.state === "ready";
  const key = tempoKey(view.project, clip);
  const { track, clip: id, sound } = at;
  useEffect(() => {
    want(ready ? { at: { track, clip: id, sound }, key } : null);
  }, [want, ready, track, id, sound, key]);
  useEffect(
    () => () => {
      want(null);
    },
    [want],
  );
  return { wish: { at, key }, tempo: ready && answer?.key === key ? answer.tempo : null };
}
