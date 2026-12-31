import { expect, test } from "vitest";
import { SIGNATURES } from "./keymapSignature";

test("each of the three commands has a row, and only closing the panel sends nothing", () => {
  const written = JSON.stringify(SIGNATURES);
  for (const command of ["signature_change_set", "signature_change_move", "signature_change_remove"])
    expect(written).toContain(`["${command}"]`);
  const silent = SIGNATURES.filter(({ produces }) => produces.kind === "ui").map(({ id }) => id);
  expect(silent).toEqual(["song_signature_close"]);
});
