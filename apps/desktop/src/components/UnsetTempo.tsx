import type { ComponentProps } from "react";
import type { SoundClip } from "../logic/clips";
import { longKey } from "../logic/longTempo";
import { stateOf } from "../logic/sampleState";
import type { AssetId, View } from "../types";
import { HeardTempo } from "./HeardTempo";
import { LongTempo } from "./LongTempo";

interface Props extends ComponentProps<typeof LongTempo>, ComponentProps<typeof HeardTempo> {
  view: View;
  clip: SoundClip;
  asset: AssetId;
}

/** もとのテンポを決めていないクリップの、音から聞こえたテンポ。メモリに入らない音は、押すまで聞かない。音か区間が替われば、はじめから。 */
export function UnsetTempo({ view, at, clip, asset, heard, run }: Props) {
  if (stateOf(view, asset)?.state !== "streamed") return <HeardTempo heard={heard} run={run} />;
  return <LongTempo key={longKey(view.project, clip)} at={at} />;
}
