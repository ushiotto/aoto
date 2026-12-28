import type { ComponentProps } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { returnAll, returnTrack } from "../logic/songSource";
import type { Track } from "../types";
import { OpButton } from "./OpButton";

const AT_ONCE = "⌥ を押しながら押すか ⌥ Enter なら、いますぐ";

interface Props {
  run: (action: Action) => void;
}

/** 押せば次の境界で戻し、⌥ を押しながら押すか ⌥ Enter なら、いますぐ戻すボタン。 */
function Return({ back, ...rest }: { back: (now: boolean) => void } & ComponentProps<typeof OpButton>) {
  const target = useKeyTarget({
    at_once: () => {
      back(true);
    },
  });
  return (
    <OpButton
      {...rest}
      {...target}
      className="song-tool"
      onClick={(e) => {
        back(e.altKey);
      }}
    />
  );
}

/** トラックを曲に戻すボタン。曲から離れているか、離れようとしている行にだけ出る。 */
export function ReturnButton({ track, run }: Props & { track: Pick<Track, "id" | "name"> }) {
  return (
    <Return
      operation="track_return"
      aria-label={`${track.name} を曲に戻す`}
      title={`次の境界で、曲に戻す (${AT_ONCE})`}
      back={(now) => {
        run(returnTrack(track.id, now));
      }}
    >
      ↩
    </Return>
  );
}

/** すべてのトラックを曲に戻すボタン。離れているトラックが無ければ、押せない。 */
export function ReturnAll({ away, run }: Props & { away: boolean }) {
  return (
    <Return
      operation="song_return"
      aria-label="すべてのトラックを曲に戻す"
      title={away ? `すべてのトラックを、次の境界で、曲に戻す (${AT_ONCE})` : "どのトラックも、曲から離れていない"}
      disabled={!away}
      back={(now) => {
        run(returnAll(now));
      }}
    >
      ↩ 曲
    </Return>
  );
}
