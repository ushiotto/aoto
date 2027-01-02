import type { Found } from "../hooks/useFound";
import { useKnownKit, type KnownKit } from "../hooks/useKnownKit";
import { usePads } from "../hooks/usePads";
import type { Session } from "../hooks/useSession";
import { drumsOf, PADS_UNREAD, padTarget, whyNoPad } from "../logic/foundPads";
import { plain } from "../logic/plainText";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";
import { PadGrid } from "./PadGrid";

interface Props {
  view: View;
  found: Found;
  session: Pick<Session, "sound" | "run" | "selected">;
}

/** 選んでいるトラックがドラムなら、そのパッドのマス目。ほかのトラックなら、何も出ない。 */
export function FoundPads(props: Props) {
  const track = drumsOf(props.view.project, props.session.selected);
  return track === null ? null : <Known key={track.id} {...props} track={track} />;
}

function Known({ track, ...props }: Props & { track: Track }) {
  const kit = useKnownKit(props.view, track, props.session.run);
  return kit === null ? <p className="dim">{PADS_UNREAD}</p> : <Board {...props} {...kit} />;
}

/**
 * 音を探す欄の中の、選んでいるドラムのパッド。見つけた音は、マスへ運ぶか、マスを選んでボタンで入れる (どちらも依頼は 1 つ)。
 * マス目のキーは、デバイスの欄のものと同じ: Enter でそのパッドを聞き、Delete で消す。
 */
function Board({ view, track, busy, run, found: { list, why, start }, session }: Props & KnownKit) {
  const pads = usePads(view, track, session.sound.send, run);
  const { note } = pads.choice;
  const place = { track: track.id, note, pad: pads.pad?.id ?? null };
  const target = padTarget(view.project, place);
  const unfit = target === null ? whyNoPad(view.project, place) : null;
  const refused = why ?? (busy ? PADS_UNREAD : unfit);
  const isReady = list.choice !== null && refused === null;
  return (
    <section className="pad-kit found-pads" aria-busy={busy} aria-label={`${plain(track.name)} のキット`}>
      <PadGrid
        track={track}
        pads={pads}
        prefix={plain(track.name)}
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
