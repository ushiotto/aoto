// 離して送り、答えを待っているもの (エンベロープの点とワープのマーカーの並び、ノート、LFO の値)。答えが来るまで、アプリの並びに重ねて描く: 離したとたんに、前の場所へ
// 戻って見えない。描くのも、押したところに何があるかも、次のドラッグのもとも、この重ねた並び 1 つ。React にも DOM にも依存しない。
import type { Alone, Ends } from "./action";

/** 1 度に替わるところ `Part` が、並び `Line` のどこか。点とマーカーは番号で指すので、並びがまるごと 1 つ。ノートは ID で指すので、ノート 1 つ。 */
export interface Parts<Line, Part> {
  /** `line` の中の、`part` と同じものの、いまの姿。もう無ければ undefined。 */
  own: (line: Line, part: Part) => Part | undefined;
  /** `line` の、`part` と同じものを、`part` の姿にしたもの。 */
  put: (line: Line, part: Part) => Line;
  same: (a: Part, b: Part) => boolean;
  /**
   * いまの姿 `now` が、待っているものの前かあとの姿 `seen` だけでできているか。書かなければ、`seen` のどれかと同じか。替わるところが、いくつもの
   * もの (選んだノート) の集まりなら、1 つずつ見る: 待っているもの 2 つが、同じノートを違う組で動かしていることがある。
   */
  isSeen?: (now: Part, seen: readonly Part[]) => boolean;
}
/** 並びがまるごと 1 つ。 */
export const whole = <Line>(same: (a: Line, b: Line) => boolean): Parts<Line, Line> => ({
  own: (line) => line,
  put: (_, part) => part,
  same,
});

/** 送った替わり方 1 つ。行く末は、`told` のどれにも、1 度だけ伝わる。 */
export interface Sent<Part> {
  from: Part;
  to: Part;
  told: Ends[];
}

/** 何の並びか (`key`) と、送った順の、答えを待っているもの。 */
export interface OnWay<Part> {
  key: string;
  sent: readonly Sent<Part>[];
}

/** アプリの並び `line` に、待っているものを順に重ねたもの。前のものが断られたら、それを見て動かしたものも、重ならない。 */
export const laidOver = <Line, Part>(line: Line, sent: readonly Sent<Part>[], parts: Parts<Line, Part>): Line =>
  sent.reduce((now, { from, to }) => {
    const own = parts.own(now, from);
    return own !== undefined && parts.same(own, from) ? parts.put(now, to) : now;
  }, line);

/**
 * まだ重ねていてよいもの。同じものの並びで、替わるところのアプリの姿が、待っているもののどれかの前かあとのあいだだけ。違えば、ほかの誰かが
 * 変えたので、もう重ねない。1 つも無ければ null。
 */
export function liveOnWay<Line, Part>(
  held: OnWay<Part>,
  key: string | null,
  line: Line,
  { own, same, isSeen = (now, seen) => seen.some((one) => same(now, one)) }: Parts<Line, Part>,
): OnWay<Part> | null {
  if (held.key !== key) return null;
  const seen = held.sent.flatMap(({ from, to }) => [from, to]);
  const sent = held.sent.filter((one) => {
    const now = own(line, one.from);
    return now !== undefined && isSeen(now, seen);
  });
  if (sent.length === 0) return null;
  return sent.length === held.sent.length ? held : { key, sent };
}

/** `one` を送った。 */
export const withSent = <Part>(held: OnWay<Part> | null, key: string, one: Sent<Part>): OnWay<Part> => ({
  key,
  sent: [...(held?.key === key ? held.sent : []), one],
});

/** `one` の行く末が決まった。通っても・断られても・分からなくても、もう重ねない。 */
export const withoutSent = <Part>(held: OnWay<Part> | null, one: Sent<Part>): OnWay<Part> | null =>
  held?.sent.includes(one) === true ? { ...held, sent: held.sent.filter((other) => other !== one) } : held;

/** `action` の行く末を、`one` を待つところのすべてにも伝える。 */
export const toldTo = <Part>(action: Alone, one: Sent<Part>): Alone => ({
  ...action,
  passed(view) {
    for (const ends of [action, ...one.told]) ends.passed?.(view);
  },
  refused(sent) {
    for (const ends of [action, ...one.told]) ends.refused?.(sent);
  },
});
