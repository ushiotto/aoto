// シーンのフォローアクション (起動した行が決めた長さだけ鳴ったあとに、行ごとすること) を、画面から変えるときの Command と、画面での
// 読み方。DOM に依存しない。
import type { Project, Ref, Scene, SceneDeed, SceneFollow, SceneFollowUnit, SceneId, SlotPhase, View } from "../types";
import type { Intent, ScreenCommand } from "./action";
import { movedChance, PLAIN_LABELS, PLAINS, wordsOf, type Plain } from "./followDeeds";
import type { Direction } from "./trackCommands";

export const SCENE_FOLLOW_UNITS = ["beats", "bars"] as const;
export const SCENE_FOLLOW_UNIT_LABELS: Readonly<Record<SceneFollowUnit, string>> = { beats: "拍", bars: "小節" };

/** 欄で選べるもの。シーンの名指しは `scene:3`。 */
export type SceneChoice = Plain | `scene:${number}`;

interface Option {
  value: SceneChoice;
  label: string;
  deed: SceneDeed<Ref<SceneId>>;
}

/** すること。決まったもののあとに、シーンが並ぶ。名前は重なってよいので、番号も出す。 */
const optionsOf = ({ scenes }: Project): Option[] => [
  ...PLAINS.map((type) => ({ value: type, label: PLAIN_LABELS[type], deed: { type } })),
  ...scenes.map(({ id, name }, index): Option => ({
    value: `scene:${id}`,
    label: `→ ${index + 1} ${name}`,
    deed: { type: "scene", scene: { id } },
  })),
];

/** 欄に出す選択肢と、その名前。 */
export function sceneChoices(project: Project): { options: SceneChoice[]; labels: Record<SceneChoice, string> } {
  const all = optionsOf(project);
  const labels: Record<SceneChoice, string> = { ...PLAIN_LABELS };
  for (const { value, label } of all) labels[value] = label;
  return { options: all.map(({ value }) => value), labels };
}

/** 欄がいま選んでいるもの。 */
export const choiceOf = (deed: SceneDeed<SceneId>): SceneChoice =>
  deed.type === "scene" ? `scene:${deed.scene}` : deed.type;

/** 何も決めていないシーンに、することを選んだときの、残りの値: 4 小節ごとに、いつも A。 */
const NEW: SceneFollow = {
  count: 4,
  unit: "bars",
  a: { type: "next" },
  chance_a: 100,
  b: { type: "nothing" },
  chance_b: 0,
};

const byRef = (deed: SceneDeed<SceneId>): SceneDeed<Ref<SceneId>> =>
  deed.type === "scene" ? { type: "scene", scene: { id: deed.scene } } : deed;

interface Written extends Omit<SceneFollow, "a" | "b"> {
  a: SceneDeed<Ref<SceneId>>;
  b: SceneDeed<Ref<SceneId>>;
}

/** 送る直前の中身から、変わったところだけを替えた設定を送る。シーンか、設定か、選んだシーンがもうなければ、送らない。 */
const changed =
  (id: SceneId, change: (now: SceneFollow, project: Project) => Partial<Written> | null, start?: SceneFollow): Intent =>
  (project: Project) => {
    const scene = project.scenes.find((own) => own.id === id);
    const now = scene?.follow ?? start;
    if (!scene || now === undefined) return null;
    const fields = change(now, project);
    if (fields === null) return null;
    return { type: "scene_set_follow", scene: { id }, ...now, a: byRef(now.a), b: byRef(now.b), ...fields };
  };

const deedOf = (project: Project, choice: SceneChoice) =>
  optionsOf(project).find(({ value }) => value === choice)?.deed;

/** フォローアクションをなくす。 */
export const clearSceneFollow = (id: SceneId): ScreenCommand => ({ type: "scene_clear_follow", scene: { id } });

/** A (すること) を選ぶ。まだ何も決めていなければ、4 小節ごとに。 */
export const setSceneAction = (id: SceneId, choice: SceneChoice): Intent =>
  changed(
    id,
    (_now, project) => {
      const a = deedOf(project, choice);
      return a ? { a } : null;
    },
    NEW,
  );

/** B (A にならなかったときにすること) を選ぶ。 */
export const setSceneOther = (id: SceneId, choice: SceneChoice): Intent =>
  changed(id, (_now, project) => {
    const b = deedOf(project, choice);
    return b ? { b } : null;
  });

export const setSceneUnit = (id: SceneId, unit: SceneFollowUnit): Intent => changed(id, () => ({ unit }));

/** 間隔を 1 動かす (多すぎれば、アプリが断る)。1 より下は、送らない。 */
export const stepSceneCount = (id: SceneId, direction: Direction): Intent =>
  changed(id, ({ count }) => (count + direction < 1 ? null : { count: count + direction }));

/** A になる割合を 1 段動かす。 */
export const stepSceneChance = (id: SceneId, direction: Direction): Intent =>
  changed(id, (now) => movedChance(now, direction));

/** ボタンの説明。フォローアクションがなければ空。 */
export function sceneFollowWords(project: Project, { follow }: Scene): string {
  if (follow === undefined) return "";
  const { labels } = sceneChoices(project);
  const named = (deed: SceneDeed<SceneId>) => labels[choiceOf(deed)] ?? "";
  return wordsOf(follow, SCENE_FOLLOW_UNIT_LABELS, [named(follow.a), named(follow.b)]);
}

/** 行は、止まるのを待たない (トラックごとに止まる)。 */
export type RowPhase = Exclude<SlotPhase, "stopping">;
export const ROW_WORDS: Readonly<Record<RowPhase, string>> = {
  queued: "次の境界で始まる",
  playing: "この行が進んでいる",
};

/** シーン `id` の行が進んでいるか、待っているか。両方なら (鳴らし直した)、進んでいる。 */
export function rowPhase({ playhead }: Pick<View, "playhead">, id: SceneId): RowPhase | null {
  const own = (playhead.rows ?? []).filter(({ scene }) => scene === id);
  if (own.some(({ phase }) => phase === "playing")) return "playing";
  return own.length > 0 ? "queued" : null;
}
