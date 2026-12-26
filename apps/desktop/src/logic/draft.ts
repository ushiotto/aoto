// いつも出ている入力欄 (範囲の両端) の、打ちかけ。欄ごとに「何を見て打ちはじめたか」を持ち、それが替わったら、その欄の打ちかけだけを
// 捨てる。DOM にも React にも依存しない。
//
// 欄をまるごと作り直して打ちかけを捨てると、答えが届いただけで、フォーカスと、ほかの欄に打っていたものまで消える。

/** 欄 1 つの、いま見せているもの。 */
export interface Field {
  text: string;
  /** その文字が何のことか (値と、読み方を決めるもの)。替わったら、打ちかけは別のものへの答えになる。 */
  on: string;
}
export type Fields<F extends string> = Readonly<Record<F, Field>>;

interface Typed {
  on: string;
  text: string;
  /** 最後に送った文字。まだ送っていなければ null。 */
  sent: string | null;
}
export type Drafts<F extends string> = ReadonlyMap<F, Typed>;
/** 打った欄の文字。触っていない欄は、書かない: いまの値を送ると、見ていないあいだの変更 (Undo など) を打ち消す。 */
export type Texts<F extends string> = Readonly<Partial<Record<F, string>>>;

/** まだ使える打ちかけ。どれも使えるなら、同じものを返す。 */
export function liveDrafts<F extends string>(drafts: Drafts<F>, fields: Fields<F>): Drafts<F> {
  const live = Array.from(drafts).filter(([name, { on }]) => on === fields[name].on);
  return live.length === drafts.size ? drafts : new Map(live);
}

export const typeIn = <F extends string>(drafts: Drafts<F>, fields: Fields<F>, name: F, text: string): Drafts<F> =>
  new Map(drafts).set(name, { on: fields[name].on, text, sent: drafts.get(name)?.sent ?? null });

export const textOf = <F extends string>(drafts: Drafts<F>, fields: Fields<F>, name: F): string =>
  drafts.get(name)?.text ?? fields[name].text;

/**
 * 確定するもの。送ったあとに何も打っていなければ null (Enter のあと、答えの前に欄を出ても、もう 1 度は送らない)。
 * 送ってまだ通っていない欄も入れる: 片方だけでは断られた範囲も、両方そろえば通る。
 */
export function unsent<F extends string>(drafts: Drafts<F>, fields: Fields<F>): Texts<F> | null {
  const typed = Array.from(drafts).filter(([name, { text, sent }]) => sent !== null || text !== fields[name].text);
  if (typed.every(([, { text, sent }]) => text === sent)) return null;
  const texts: Partial<Record<F, string>> = {};
  for (const [name, { text }] of typed) texts[name] = text;
  return texts;
}

/** 送った。 */
export const settle = <F extends string>(drafts: Drafts<F>): Drafts<F> =>
  new Map(Array.from(drafts, ([name, typed]) => [name, { ...typed, sent: typed.text }]));

/** 読めなかった: 最後に送ったものか、もとの表示に戻す。 */
export const giveUp = <F extends string>(drafts: Drafts<F>): Drafts<F> =>
  new Map(
    Array.from(drafts).flatMap(([name, typed]) =>
      typed.sent === null ? [] : [[name, { ...typed, text: typed.sent }] as const],
    ),
  );
