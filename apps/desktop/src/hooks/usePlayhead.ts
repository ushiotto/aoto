import { useEffect, useEffectEvent, useRef, useState } from "react";
import { moves, positionAt, still, type Anchor, type Moment } from "../logic/playhead";
import type { Playhead, View } from "../types";
import { tempoAt } from "../logic/timed";

/** 描いた位置と、そのもとになった「受け取った位置」。 */
interface Drawn<Text extends string> {
  playhead: Playhead;
  text: Text;
}

/**
 * いまの再生位置。アプリから届くのは、答えごとの位置 1 つ (View.playhead) と、変更が当たったあとの訂正 1 つ。動いている
 * あいだは、画面の描画に合わせて先を求める (src/logic/playhead.ts)。位置のための依頼は送らない。
 * 再生を頼んでいなければ、届いた位置がまだ動いていても (止める前に読んだもの)、すぐに止め、描画の予約もしない。
 *
 * `show` は、位置を画面に出す形にする (出る文字が変わったときだけ、描き直される)。
 */
export function usePlayhead<Text extends string>(view: View, show: (moment: Moment) => Text): Text {
  const { playhead, project } = view;
  const moving = view.runtime.transport.playing && moves(playhead);
  const [drawn, setDrawn] = useState<Drawn<Text> | null>(null);
  const format = useEffectEvent(show);
  const tempo = tempoAt(project, playhead.beats);
  const loop = project.transport.loop;
  useEffect(() => {
    let frame = 0;
    if (moving) {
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
  }, [playhead, moving, tempo, loop]);
  // 動かない位置と、まだ 1 度も描いていない位置は、受け取ったまま。
  return moving && drawn?.playhead === playhead
    ? drawn.text
    : show(still(playhead, view.runtime.transport.playing && playhead.count_in_left !== undefined));
}

/** 押したときの再生位置を答える関数。動いているあいだも、描き直さない。 */
export function usePlaceNow({ playhead, project, runtime }: View): () => Pick<Moment, "beats"> & { rolling: boolean } {
  const anchor = useRef<Anchor | null>(null);
  const tempo = tempoAt(project, playhead.beats);
  const { loop } = project.transport;
  useEffect(() => {
    anchor.current = { playhead, receivedMs: performance.now(), tempo, loop };
  }, [playhead, tempo, loop]);
  const moving = runtime.transport.playing && moves(playhead);
  return () => {
    const { beats } = moving && anchor.current ? positionAt(anchor.current, performance.now()) : still(playhead, false);
    return { beats, rolling: moving };
  };
}
