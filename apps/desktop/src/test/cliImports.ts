// 音声ファイルを取り込む依頼の、CLI の行の例 (cliExamples.ts の一部)。
import type { Request } from "../types";

const SEEN = { expected_document: "9f3c2a1b00e4d571.2", expected_revision: 12 };

export const IMPORTS: Request[] = [
  { op: "assets_import", order: { files: ["/tmp/my kick.wav", "/tmp/-hat.wav"] }, ...SEEN },
  {
    op: "assets_import",
    order: { files: ["/tmp/a.wav", "/tmp/b.wav"], into: { type: "slots", track: { id: 90 }, scene: { id: 2 } } },
    ...SEEN,
  },
  { op: "assets_import", order: { files: ["/tmp/a.wav"], into: { type: "pads", track: 1, note: 36 } } },
  { op: "asset_import", path: "/tmp/my kick.wav", ...SEEN },
  { op: "asset_import", path: "/tmp/-loop.wav", into: { type: "slot", track: { id: 90 }, scene: { id: 2 } }, ...SEEN },
  { op: "asset_import", path: "/tmp/kick.wav", into: { type: "sampler", track: { id: 7 } }, ...SEEN },
  { op: "asset_import", path: "/tmp/wave.wav", into: { type: "table", track: { id: 7 } }, ...SEEN },
  { op: "asset_import", path: "/tmp/break.wav", into: { type: "new_audio_track", scene: 2 } },
  {
    op: "asset_import",
    path: "/tmp/-break.wav",
    into: { type: "sliced", scene: { id: 2 }, by: { type: "hits" } },
    seen: "0f3c",
    ...SEEN,
  },
  { op: "asset_import", path: "/tmp/break.wav", into: { type: "sliced", scene: 2, by: { type: "grid", beats: 0.5 } } },
  {
    op: "asset_import",
    path: "/tmp/break.wav",
    into: { type: "sliced", scene: 1, by: { type: "at", frames: [1, 48_000] } },
  },
];
