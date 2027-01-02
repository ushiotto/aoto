import type { ComponentProps } from "react";
import { useKnownKit, type KnownKit } from "../hooks/useKnownKit";
import { usePads, type PadHearing } from "../hooks/usePads";
import { keyPad } from "../logic/keyFocus";
import { addPad } from "../logic/pads";
import { noteName } from "../logic/rollMath";
import { OpButton } from "./OpButton";
import { PadBar } from "./PadBar";
import { PadFace } from "./PadFace";
import { PadGrid } from "./PadGrid";

interface Props extends Omit<ComponentProps<typeof PadFace>, "pad"> {
  hear: PadHearing;
}

/** ドラムの音源の中身: パッドのマス目と、選んだマス (空なら、足すボタン)。 */
export function PadKit({ hear, ...face }: Props) {
  const kit = useKnownKit(face.view, face.track, face.run);
  return kit === null ? <p className="dim">パッドを読んでいます…</p> : <KnownPads {...face} {...kit} hear={hear} />;
}

/** パッドの分かっているキット。 */
function KnownPads({ hear, busy, ...face }: Omit<Props, keyof KnownKit> & KnownKit) {
  const { view, track, prefix, run } = face;
  const pads = usePads(view, track, hear, run);
  const { choice, pad } = pads;
  const key = noteName(choice.note);
  return (
    <section className="pad-kit" aria-busy={busy} aria-label={`${prefix} のキット`}>
      <PadGrid track={track} pads={pads} prefix={prefix} />
      <PadBar view={view} track={track} pads={pads} run={run} />
      {pad === null ? (
        <OpButton
          operation="pad_add"
          title={`${key} で鳴るパッドを足す。音は、足したあとで選ぶ`}
          onClick={() => {
            run(addPad(track, choice.note, null));
          }}
        >
          ＋ {key} にパッドを足す
        </OpButton>
      ) : (
        <div key={pad.id} className="pad-face" {...keyPad(pad.id)}>
          <PadFace {...face} pad={pad} />
        </div>
      )}
    </section>
  );
}
