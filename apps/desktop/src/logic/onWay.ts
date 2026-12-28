// 離して送り、答えを待っている並び (エンベロープの点、ワープのマーカー)。答えが来るまで、アプリの並びに重ねて描く: 離したとたんに、前の場所へ
// 戻って見えない。描くのも、押したところに何があるかも、次のドラッグのもとも、この重ねた並び 1 つ。React にも DOM にも依存しない。
import type { Alone, Ends } from "./action";

/** 並びを見比べる。 */
export type Same<Line> = (a: Line, b: Line) => boolean;

/** 送った並びの替わり方 1 つ。行く末は、`told` のどれにも、1 度だけ伝わる。 */
export interface Sent<Line> {
  from: Line;
  to: Line;
  told: Ends[];
}

/** 何の並びか (`key`) と、送った順の、答えを待っているもの。 */
export interface OnWay<Line> {
  key: string;
  sent: readonly Sent<Line>[];
}

/** アプリの並び `line` に、待っているものを順に重ねたもの。前のものが断られたら、それを見て動かしたものも、重ならない。 */
export const laidOver = <Line>(line: Line, sent: readonly Sent<Line>[], same: Same<Line>): Line =>
  sent.reduce((now, { from, to }) => (same(now, from) ? to : now), line);

/** まだ重ねていてよいか: 同じものの並びで、アプリの並びが、待っているもののどれかの前かあと。違えば、ほかの誰かが変えたので null。 */
export function liveOnWay<Line>(held: OnWay<Line>, key: string | null, line: Line, same: Same<Line>) {
  const isOwn = held.sent.some(({ from, to }) => same(line, from) || same(line, to));
  return held.key === key && isOwn ? held : null;
}

/** `one` を送った。 */
export const withSent = <Line>(held: OnWay<Line> | null, key: string, one: Sent<Line>): OnWay<Line> => ({
  key,
  sent: [...(held?.key === key ? held.sent : []), one],
});

/** `one` の行く末が決まった。通っても・断られても・分からなくても、もう重ねない。 */
export const withoutSent = <Line>(held: OnWay<Line> | null, one: Sent<Line>): OnWay<Line> | null =>
  held?.sent.includes(one) === true ? { ...held, sent: held.sent.filter((other) => other !== one) } : held;

/** `action` の行く末を、`one` を待つところのすべてにも伝える。 */
export const toldTo = <Line>(action: Alone, one: Sent<Line>): Alone => ({
  ...action,
  passed(view) {
    for (const ends of [action, ...one.told]) ends.passed?.(view);
  },
  refused(sent) {
    for (const ends of [action, ...one.told]) ends.refused?.(sent);
  },
});
