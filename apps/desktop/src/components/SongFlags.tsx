import { FLAG_ATTRIBUTE, type SignatureHand } from "../hooks/useSongSignature";
import { flagText } from "../logic/rulerNumbers";
import { formatSignature } from "../logic/transport";
import { OpButton } from "./OpButton";

/** 目盛りの上の、拍子の変わるところの旗: 小節の番号と拍子。押せば下の欄に開き、引けば移す。 */
export function SongFlags({ hand }: { hand: SignatureHand }) {
  return hand.flags.map(({ key, at, bar, signature, left, thin }) => (
    <OpButton
      key={key}
      {...{ [FLAG_ATTRIBUTE]: at }}
      operation="song_signature_flag"
      className={`song-flag${thin === null ? "" : " thin"}`}
      aria-label={`小節 ${bar} から ${formatSignature(signature)}`}
      aria-pressed={hand.open?.at === at}
      title={`小節 ${bar} から ${formatSignature(signature)}。押すと、下の欄に開く。ドラッグで、移す`}
      style={{ left, ...(thin !== null && { width: thin }) }}
      onPointerDown={(e) => {
        // 目盛りの頭出しにしない。
        e.stopPropagation();
        hand.press(e, at);
      }}
      {...hand.handlers}
      onClick={(e) => {
        // ポインターで押したものは、離したところで決めてある。
        if (e.detail === 0) hand.toggle(at);
      }}
    >
      {thin === null && flagText({ bar, signature })}
    </OpButton>
  ));
}
