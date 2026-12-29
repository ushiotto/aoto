import type { Found } from "../hooks/useFound";
import { usePads } from "../hooks/usePads";
import type { Session } from "../hooks/useSession";
import { drumsOf, PADS_FULL, padTarget, type PadLanding } from "../logic/foundPads";
import { plain } from "../logic/plainText";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";
import { PadGrid } from "./PadGrid";

interface Props {
  view: View;
  found: Found;
  landing: PadLanding | null;
  session: Pick<Session, "sound" | "run" | "selected">;
}

/** 選んでいるトラックがドラムなら、そのパッドのマス目。ほかのトラックなら、何も出ない。 */
export function FoundPads(props: Props) {
  const track = drumsOf(props.view.project, props.session.selected);
  return track === null ? null : <Kit key={track.id} {...props} track={track} />;
}

/**
 * 音を探す欄の中の、選んでいるドラムのパッド。見つけた音は、マスへ運ぶか、マスを選んでボタンで入れる (どちらも依頼は 1 つ)。
 * マス目のキーは、デバイスの欄のものと同じ: Enter でそのパッドを聞き、Delete で消す。
 */
function Kit({ view, track, found: { list, why, start }, landing, session }: Props & { track: Track }) {
  const pads = usePads(view, track, session.sound.send, session.run);
  const { note } = pads.choice;
  const target = padTarget(view.project, { track: track.id, note, pad: pads.pad?.id ?? null });
  const refused = why ?? (target === null ? PADS_FULL : null);
  const isReady = list.choice !== null && refused === null;
  return (
    <section className="pad-kit found-pads" aria-label={`${plain(track.name)} のキット`}>
      <PadGrid
        track={track}
        pads={pads}
        prefix={plain(track.name)}
        landing={landing}
        middle={
          <OpButton
            operation="sound_import"
            className="fit"
            disabled={!isReady}
            title={list.choice === null ? "先に、上の一覧で音を選ぶ" : (refused ?? target?.title)}
            onClick={() => {
              if (target !== null) start(target);
            }}
          >
            {target?.label ?? "パッドを足せない"}
          </OpButton>
        }
      />
    </section>
  );
}
