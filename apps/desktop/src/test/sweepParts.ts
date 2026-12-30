// 長いテストを、番号のついたファイルに分けたとき、どの組も、ちょうど 1 つのファイルが受け持つことを確かめる。
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { SRC } from "./sources";

/** `src/test/` の、名前が `files` に合うファイルが、`call(<番号>);` で受け持つ番号。小さい順。 */
export function partsIn(files: RegExp, call: string): number[] {
  const folder = join(SRC, "test");
  return readdirSync(folder)
    .filter((name) => files.test(name))
    .flatMap((name) =>
      Array.from(readFileSync(join(folder, name), "utf8").matchAll(new RegExp(String.raw`^${call}\((\d+)\);$`, "gmu"))),
    )
    .map(([, part]) => Number(part))
    .toSorted((a, b) => a - b);
}
