import { expect, test } from "vitest";
import { formatBytes } from "./bytes";

test("sizes are readable", () => {
  expect([0, 1023, 1024, 1536, 5 * 1024 ** 2, 3 * 1024 ** 3, 2048 * 1024 ** 3].map((n) => formatBytes(n))).toEqual([
    "0 B",
    "1023 B",
    "1.0 KiB",
    "1.5 KiB",
    "5.0 MiB",
    "3.0 GiB",
    "2048.0 GiB",
  ]);
});
