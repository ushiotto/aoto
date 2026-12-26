import { useState, type Dispatch, type SetStateAction } from "react";

/**
 * 何かに付いている、途中の状態 (ドラッグ、消してよいかの確認、打ちかけ)。`live` が null を返したら (付いていたものが消えた・替わった)、
 * そこで捨てる: 同じものが Undo で戻ってきても、続きにしない。離した・確かめた・打ち終えたときに、別のものへ届かない。
 *
 * `live` が別のものを返したら、それに替わる (足した点が届いて、選んだ点になった)。同じままなら、`held` をそのまま返すこと。
 *
 * 途中の状態は、どれもこれで持つ (src/test/unfinished.test.tsx が、消えて戻ったものを続けないことを、1 つずつ確かめる)。
 */
export function useBound<T>(live: (held: T) => T | null): [T | null, Dispatch<SetStateAction<T | null>>] {
  const [held, setHeld] = useState<T | null>(null);
  const now = held === null ? null : live(held);
  if (now !== held) setHeld(now);
  return [now, setHeld];
}
