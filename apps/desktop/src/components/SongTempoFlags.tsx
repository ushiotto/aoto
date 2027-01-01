import { TEMPO_ATTRIBUTE, type TempoHand } from "../hooks/useSongTempo";
import { shortTempo } from "../logic/songPace";
import { OpButton } from "./OpButton";

/** 目盛りの下の半分の、テンポの変わるところの旗。押せば下の欄に開き、引けば移す。 */
export function SongTempoFlags({ hand }: { hand: TempoHand }) {
  return hand.flags.map(({ key, at, bpm, place, left, thin }) => (
    <OpButton
      key={key}
      {...{ [TEMPO_ATTRIBUTE]: at }}
      operation="song_tempo_flag"
      className={`song-flag tempo-flag${thin === null ? "" : " thin"}`}
      aria-label={`${place} から ${shortTempo(bpm)} BPM`}
      aria-pressed={hand.open?.at === at}
      title={`${place} から ${shortTempo(bpm)} BPM。押すと、下の欄に開く。ドラッグで、移す`}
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
      {thin === null && shortTempo(bpm)}
    </OpButton>
  ));
}
