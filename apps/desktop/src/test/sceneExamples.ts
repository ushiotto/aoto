import type { Command } from "../types";

/** シーンの並びの、画面の下に出る行の例 (src/logic/cli.test.ts)。 */
export const SCENE_EXAMPLES: Command[] = [
  { type: "scene_add", name: "Drop 2" },
  { type: "scene_insert", position: 2, name: "Bridge" },
  { type: "scene_rename", scene: { id: 3 }, name: "-x" },
  { type: "scene_remove", scene: 4 },
  { type: "scene_move", scene: { id: 3 }, position: 1 },
  { type: "scene_duplicate", scene: { id: 3 } },
];
