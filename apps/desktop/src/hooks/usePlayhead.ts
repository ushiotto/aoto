import { useEffect, useEffectEvent, useState } from "react";
import { moves, positionAt, type Anchor, type Moment } from "../logic/playhead";
import type { Playhead, View } from "../types";

/** 描いた位置と、そのもとになった「受け取った位置」。 */
interface Drawn {
  playhead: Playhead;
  text: string;
}

/**
 * いまの再生位置。アプリから届くのは、答えごとの位置 1 つ (View.playhead)。動いているあいだは、画面の描画に合わせて
 * 先を求める (src/logic/playhead.ts)。位置のための依頼は送らない。
 *
 * `show` は、位置を画面に出す形にする (出る文字が変わったときだけ、描き直される)。
 */
export function usePlayhead(view: View, show: (moment: Moment) => string): string {
  const { playhead, project } = view;
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const format = useEffectEvent(show);
  const tempo = project.tempo;
  const loop = project.transport.loop;
  useEffect(() => {
    let frame = 0;
    if (moves(playhead)) {
      // 受け取った位置が替わるたびに、そのときの時刻から数え直す。
      const anchor: Anchor = { playhead, receivedMs: performance.now(), tempo, loop };
      frame = requestAnimationFrame(function draw(now) {
        const text = format(positionAt(anchor, now));
        setDrawn((before) => (before?.playhead === playhead && before.text === text ? before : { playhead, text }));
        frame = requestAnimationFrame(draw);
      });
    }
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [playhead, tempo, loop]);
  // 動かない位置と、まだ 1 度も描いていない位置は、受け取ったまま。
  return drawn?.playhead === playhead && moves(playhead)
    ? drawn.text
    : show({ beats: playhead.beats, countingIn: playhead.count_in_left !== undefined });
}
