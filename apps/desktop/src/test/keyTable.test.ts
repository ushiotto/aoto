// 割り当てを変えていなければ、どのキーも、割り当てを変えられるようになる前と同じことをする。
import { join } from "node:path";
import { expect, test } from "vitest";
import { keyTable } from "./keyTable";
import { SRC } from "./sources";

test("without a setting every key does what the table says, in every place and field", async () => {
  await expect(
    `${keyTable().join("\n")}\n`,
    "既定のキーがすることが、src/test/keys.default.txt と違います。意図して既定を変えたなら、`npx vitest run src/test/keyTable.test.ts -u` で作り直し、差分を見てからコミットしてください。",
  ).toMatchFileSnapshot(join(SRC, "test/keys.default.txt"));
});
