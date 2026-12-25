// 前の起動の作業の手順 (src/logic/recovery.ts) のテストが使う、作業と表示と、手順を始めたところ。
import { createRecoveries, type RecoveryState } from "../logic/recovery";
import type { View } from "../types";
import { choiceScene } from "./choiceHarness";
import { recoverable, view } from "./fixtures";

export const SONG = "/music/song.aoto";
export const NEXT = "00000000000000a1.1";
export const A = recoverable({ journal: "00000000000000b1.0", path: SONG, modified_ms: 1000 });
export const B = recoverable({ journal: "00000000000000b1.1", path: "/music/other.aoto", modified_ms: 2000 });
export const BROKEN = recoverable({ journal: "00000000000000b1.2", path: null, problem: "not a journal" });
export const CLEAN = view({ revision: 3, sequence: "5", recovery: [A, B, BROKEN], recovery_bytes: 300 });
export const DIRTY: View = { ...CLEAN, dirty: true };
export const SEEN = { expected_document: CLEAN.document, expected_revision: 3 };
export const RECOVER_A = { op: "recover", journal: A.journal, ...SEEN };
export const DISCARD_A = { op: "recovery_discard", journal: A.journal, ...SEEN };
export const IDLE: RecoveryState = { phase: "idle" };
/** `current` のあとの表示 (`left` だけが残っている)。 */
export const after = (left: View["recovery"], change: Partial<View> = {}): View => ({
  ...view({ ...CLEAN, sequence: "6", ...change }),
  recovery: left ?? [],
  recovery_bytes: 1,
});

/** 起動して、`current` が描かれたところ。 */
export function started(current: View = CLEAN) {
  const scene = choiceScene<RecoveryState>(current);
  const recoveries = createRecoveries(scene.deps);
  recoveries.see(current);
  return { ...scene, recoveries };
}
