import type { Beyond } from "../logic/waveSight";
import { OpButton } from "./OpButton";

/** 見ている範囲の外に、ハンドルやマーカーがあることの印。押すと、いちばん近いものが見えるところへ動く。 */
export function WaveBeyond({ away, reveal }: { away: Beyond; reveal: (frame: number) => void }) {
  const { side, count, nearest, text } = away;
  return (
    <OpButton
      operation="wave_beyond"
      className={`wave-beyond ${side}`}
      aria-label={text}
      title={`${text} — 押すと、いちばん近いところへ動く`}
      onClick={() => {
        reveal(nearest);
      }}
    >
      {side === "left" ? `◀ ${count}` : `${count} ▶`}
    </OpButton>
  );
}
