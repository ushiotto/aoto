import { expect, test } from "vitest";
import { TEMPOS } from "./keymapTempo";

test("each of the three commands has a row, and only closing the panel sends nothing", () => {
  const written = JSON.stringify(TEMPOS);
  for (const command of ["tempo_change_set", "tempo_change_move", "tempo_change_remove"])
    expect(written).toContain(`["${command}"]`);
  const silent = TEMPOS.filter(({ produces }) => produces.kind === "ui").map(({ id }) => id);
  expect(silent).toEqual(["song_tempo_close"]);
});
