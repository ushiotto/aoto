import type { Command } from "../types";

/** シーンの並びの、画面の下に出る行の例 (src/logic/cli.test.ts)。 */
export const SCENE_EXAMPLES: Command[] = [
  { type: "scene_add", name: "Drop 2" },
  { type: "scene_insert", position: 2, name: "Bridge" },
  { type: "scene_rename", scene: { id: 3 }, name: "-x" },
  { type: "scene_remove", scene: 4 },
  { type: "scene_move", scene: { id: 3 }, position: 1 },
  { type: "scene_duplicate", scene: { id: 3 } },
  {
    type: "scene_set_follow",
    scene: { id: 5 },
    count: 8,
    unit: "bars",
    a: { type: "scene", scene: { id: 6 } },
    chance_a: 70,
    b: { type: "previous" },
    chance_b: 30,
  },
  {
    type: "scene_set_follow",
    scene: 1,
    count: 3,
    unit: "beats",
    a: { type: "scene", scene: 3 },
    chance_a: 0,
    b: { type: "any" },
    chance_b: 1,
  },
  { type: "scene_clear_follow", scene: 2 },
];
