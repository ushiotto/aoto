// 向きのある操作 (動かす・増やす・隣を選ぶ) の行。向きごとに 1 行にする: どの行も、することが 1 つに決まっているので、人が、向きごとに
// 好きなキーを付けられる。押されたキーから向きを読むことは、できない (`Context` に、キーが入っていない)。
import type { Chord, Operation, Produces } from "./keyPress";

/** 向き。既定のキーの矢印と、操作の名前の終わり (`note_nudge_left`)。 */
export type Arrow = "left" | "right" | "up" | "down";

const KEYS: Readonly<Record<Arrow, string>> = {
  left: "ArrowLeft",
  right: "ArrowRight",
  up: "ArrowUp",
  down: "ArrowDown",
};

interface Turn<W extends Arrow> {
  way: W;
  label: string;
  produces: Produces;
}

/** `id` の操作を、向きごとの行にする。既定のキーは、`held` と一緒に押す矢印。押しっぱなしで、くり返す。 */
export const turns = <Id extends string, W extends Arrow>(
  id: Id,
  { areas, held = {} }: Pick<Operation, "areas"> & { held?: Omit<Chord, "key"> },
  ways: readonly Turn<W>[],
): (Operation & { id: `${Id}_${W}` })[] =>
  ways.map(({ way, label, produces }) => ({
    id: `${id}_${way}`,
    label,
    chords: [{ key: KEYS[way], ...held }],
    areas,
    repeat: true,
    produces,
  }));
