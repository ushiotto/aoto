import { expect, test } from "vitest";
import { view } from "../test/fixtures";
import { commandsOf } from "./action";
import type { Context } from "./keyPress";
import { VALUES } from "./keyValues";

const song = view();
const AT: Context = {
  state: { view: song, selected: null, lifted: null },
  focus: { area: "global", field: null, note: null, local: [] },
};

test("each of them sends its own value, whatever is chosen, and only what its row says", () => {
  for (const { id, produces } of VALUES) {
    const sent = produces.build(AT).flatMap((action) => commandsOf(action, song.project));
    expect(
      sent.map(({ type }) => type),
      id,
    ).toEqual(produces.commands);
  }
});
