import { useClipTempo } from "../hooks/useClipTempo";
import type { Submit } from "../hooks/useDrafts";
import type { Action, ScreenCommand } from "../logic/action";
import { heardTitle } from "../logic/clipTempo";
import type { SoundClip } from "../logic/clips";
import { stateOf } from "../logic/sampleState";
import { scaleWarp, setWarpTempo, type WarpAt } from "../logic/warpCommands";
import type { AssetId, View } from "../types";
import { HeardTempo } from "./HeardTempo";
import { LongTempo } from "./LongTempo";
import { OpButton } from "./OpButton";
import { ValueInput } from "./TextFields";

interface Props {
  view: View;
  at: WarpAt;
  clip: SoundClip;
  asset: AssetId;
  /** もとのテンポの文字。決めていなければ null。 */
  tempo: string | null;
  /** 欄の文字が、何のことか。 */
  about: string;
  /** 打った文字から作った操作を送る。読めなければ null。 */
  send: (alone: ScreenCommand | null) => Submit | null;
  run: (action: Action) => void;
}

/** もとのテンポの欄と、÷2・×2。まだ決めていなければ、音から聞こえたテンポ。 */
export function WarpTempo({ view, at, clip, asset, tempo, about, send, run }: Props) {
  const heard = useClipTempo(view, at, clip, asset);
  if (tempo === null && stateOf(view, asset)?.state === "streamed")
    return <LongTempo key={clip.id} view={view} at={at} clip={clip} />;
  if (tempo === null) return <HeardTempo heard={heard} run={run} />;
  const title = heardTitle("音のもとのテンポ (最初から最後のマーカーまでの平均)", heard.tempo);
  return (
    <>
      <label className="warp-tempo" title={title}>
        もとのテンポ{" "}
        <ValueInput
          on={about}
          label="音のもとのテンポ (BPM)"
          value={tempo}
          read={(typed) => send(setWarpTempo(at, typed))}
        />{" "}
        BPM
      </label>
      <OpButton
        operation="warp_halve"
        aria-label="もとのテンポを半分にする"
        title="もとのテンポを半分にする (倍に読み違えたとき)"
        onClick={() => {
          run(scaleWarp(at, "halve"));
        }}
      >
        ÷2
      </OpButton>
      <OpButton
        operation="warp_double"
        aria-label="もとのテンポを 2 倍にする"
        title="もとのテンポを 2 倍にする (半分に読み違えたとき)"
        onClick={() => {
          run(scaleWarp(at, "double"));
        }}
      >
        ×2
      </OpButton>
    </>
  );
}
