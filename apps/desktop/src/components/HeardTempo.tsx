import type { Action } from "../logic/action";
import type { HeardClip } from "../hooks/useClipTempo";
import { applyTempo, offerFace, tempoDetail, tempoText } from "../logic/clipTempo";
import { OpButton } from "./OpButton";

interface Props {
  heard: HeardClip;
  run: (action: Action) => void;
}

const UNHEARD = "書くと、曲のテンポについてくる";

/** 音から聞こえたテンポと、それを使うボタン。言うだけで、押すまで何も変えない。まだ聞いていなければ、小節の数の書き方だけ。 */
export function HeardTempo({ heard: { wish, tempo }, run }: Props) {
  if (tempo === null)
    return (
      <span className="dim fit" title={UNHEARD}>
        {UNHEARD}
      </span>
    );
  return (
    <>
      <output className="dim fit" title={`${tempoText(tempo)}。${tempoDetail(tempo)}`}>
        {tempoText(tempo)}
      </output>
      {tempo.offers.map((offer) => {
        const { text, title } = offerFace(offer);
        return (
          <OpButton
            key={offer.from}
            operation="warp_heard"
            title={title}
            onClick={() => {
              run(applyTempo(wish, offer));
            }}
          >
            {text}
          </OpButton>
        );
      })}
    </>
  );
}
