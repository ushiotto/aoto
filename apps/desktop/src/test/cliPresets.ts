// プリセットの依頼の例 (src/test/cliExamples.ts の続き)。
import type { Request } from "../types";

const SEEN = { expected_document: "9f3c2a1b00e4d571.0", expected_revision: 12 } as const;

export const PRESETS: Request[] = [
  { op: "preset_save", name: "Acid, slow", track: 3 },
  {
    op: "preset_save",
    name: "-dash",
    track: "master",
    device: { id: 12 },
    overwrite: "00000000000000000000000000000abc",
    ...SEEN,
  },
  { op: "preset_list" },
  { op: "preset_load", name: "factory:Wide Room", track: { id: 90 }, position: 2, ...SEEN },
  { op: "preset_load", name: "Bass", track: 1, replaces: 3 },
  { op: "preset_rename", from: "Bass", seen: "0123456789abcdef0123456789abcdef", to: "低音 1", ...SEEN },
  { op: "preset_delete", name: "A  B", seen: "0123456789abcdef0123456789abcdef", ...SEEN },
  { op: "library_set", folder: "/Volumes/Sound disk/aoto", ...SEEN },
  { op: "library_set", folder: null },
];
