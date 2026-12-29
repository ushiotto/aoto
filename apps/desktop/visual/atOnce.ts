// 数の決まった手で、並んだものを片付ける。

/** `items` のすべてに `work` をする。同時に進めるのは `limit` 個まで。返すのは、`items` の順の答え。1 つでも失敗すれば、失敗する。 */
export async function atOnce<Item, Answer>(
  limit: number,
  items: readonly Item[],
  work: (item: Item) => Promise<Answer>,
): Promise<Answer[]> {
  const answers = new Map<number, Answer>();
  const waiting = items.entries();
  const hand = async (): Promise<void> => {
    const next = waiting.next();
    if (next.done === true) return;
    const [at, item] = next.value;
    answers.set(at, await work(item));
    await hand();
  };
  await Promise.all(Array.from({ length: limit }, hand));
  const inOrder = Array.from(answers).toSorted(([one], [other]) => one - other);
  return inOrder.map(([, answer]) => answer);
}
