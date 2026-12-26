import type { Action } from "../logic/action";
import { keyTargets, setKey } from "../logic/routing";
import type { DeviceId, Track, TrackId, View } from "../types";
import { RouteSelect } from "./RouteSelect";

interface Props {
  view: View;
  track: Track;
  device: DeviceId;
  /** いまの鍵。自分の入力なら null。 */
  source: TrackId | null;
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  run: (action: Action) => void;
}

/** コンプレッサーの鍵 (大きさを測る音) を選ぶ欄。 */
export function KeyRow({ view, track, device, source, prefix, run }: Props) {
  return (
    <div
      className="route-output"
      title="どの音の大きさで下げるか。選んだトラックの、ミュート・ソロ・音量の前の音で測る"
    >
      <span className="dim">Key</span>
      <RouteSelect
        label={`${prefix} の鍵`}
        value={source}
        first="自分の入力"
        targets={keyTargets(view, track, device)}
        onChoose={(chosen) => {
          run(setKey(track.id, device, chosen));
        }}
      />
    </div>
  );
}
