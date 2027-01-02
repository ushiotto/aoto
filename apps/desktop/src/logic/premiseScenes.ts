// シーンの依頼が当てにしていること (src/logic/premise.ts)。
import { clipsInRow, knownClips } from "./clips";
import type { Project } from "../types";
import type { SentCommand } from "./action";
import { sceneThere, type Between } from "./premiseParts";

export type SceneCommand = Extract<SentCommand, { type: `scene_${string}` }>;
export const isScene = (command: SentCommand): command is SceneCommand => command.type.startsWith("scene_");

const order = ({ scenes }: Project): string => scenes.map(({ id }) => id).join();
/** シーン `id` の行にあるクリップ (トラックの並びのまま)。分からないトラックがあれば null。 */
const row = (project: Project, id: number): string | null => {
  const at = project.scenes.findIndex((scene) => scene.id === id);
  if (clipsInRow(project, id) === null) return null;
  return project.tracks.map((track) => knownClips(track)[at]?.id ?? "-").join();
};
/** シーン `id` と一緒に消えるクリップが、見ていたまま。分からなければ、そうだとは言えない。 */
const sameRow = (id: number, { seen, now }: Between): boolean => {
  const own = row(now, id);
  return own !== null && own === row(seen, id);
};

/** 置く位置は番号で言うので、並びが見ていたままのときだけ。消すのは、一緒に消えるクリップが、見ていたものと同じときだけ。 */
export function holdsScene(command: SceneCommand, between: Between): boolean {
  const { seen, now } = between;
  if ("position" in command && order(seen) !== order(now)) return false;
  // 下に足すのと、挿すのは、何も指さない。
  if (command.type === "scene_add" || command.type === "scene_insert") return true;
  if (command.type === "scene_remove" && !sameRow(command.scene.id, between)) return false;
  return sceneThere(command, between);
}
