// CI の撮った画像を基準にするとき、変えていない画面を差分に混ぜないこと (visual/adoptPictures.ts)。
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { crc32, deflateSync } from "node:zlib";
import { afterEach, beforeEach, expect, test } from "vitest";
import { adoptPictures } from "../../visual/adoptPictures";

const SIDE = 8;
const number = (value: number) => {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(value);
  return bytes;
};
const chunk = (type: string, body: Buffer) => {
  const named = Buffer.concat([Buffer.from(type, "latin1"), body]);
  return Buffer.concat([number(body.length), named, number(crc32(named))]);
};
/** 全体が灰色で、1 画素だけ `spot` の明るさの PNG。 */
function picture(spot: number): Buffer {
  const rows = Array.from({ length: SIDE }, (_, row) =>
    Buffer.from([0, ...Array.from({ length: SIDE }, (_each, column) => (row === 3 && column === 3 ? spot : 128))]),
  );
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", Buffer.concat([number(SIDE), number(SIDE), Buffer.from([8, 0, 0, 0, 0])])),
    chunk("IDAT", deflateSync(Buffer.concat(rows))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

let home = "";
beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), "aoto-pictures-"));
});
afterEach(() => {
  rmSync(home, { recursive: true });
});
function put(folder: string, pictures: Record<string, Buffer>) {
  for (const [name, bytes] of Object.entries(pictures)) {
    mkdirSync(dirname(join(home, folder, name)), { recursive: true });
    writeFileSync(join(home, folder, name), bytes);
  }
}
const baseline = (name: string) => readFileSync(join(home, "baseline", name));

test("only pictures that CI would call different are replaced; new ones come and gone ones go", () => {
  const [before, trembled, changed] = [picture(128), picture(129), picture(200)];
  put("baseline", {
    "small/same.png": before,
    "small/trembled.png": before,
    "small/changed.png": before,
    "small/gone.png": before,
  });
  put("taken", {
    "small/same.png": before,
    "small/trembled.png": trembled,
    "small/changed.png": changed,
    "laptop/new.png": changed,
  });
  expect(adoptPictures(join(home, "taken"), join(home, "baseline"))).toEqual({
    changed: ["small/changed.png"],
    areas: ["3,3 1x1"],
    added: ["laptop/new.png"],
    removed: ["small/gone.png"],
    kept: ["small/trembled.png"],
  });
  expect(baseline("small/trembled.png").equals(before)).toBe(true);
  expect(baseline("small/changed.png").equals(changed)).toBe(true);
  expect(baseline("laptop/new.png").equals(changed)).toBe(true);
  expect(readdirSync(join(home, "baseline/small")).toSorted()).toEqual(["changed.png", "same.png", "trembled.png"]);
});

test("without any picture taken, the baseline stays as it is", () => {
  put("baseline", { "small/a.png": picture(128) });
  expect(() => adoptPictures(join(home, "taken"), join(home, "baseline"))).toThrow("撮った画像がありません");
  expect(baseline("small/a.png").equals(picture(128))).toBe(true);
});
