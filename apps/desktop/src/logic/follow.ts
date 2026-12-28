// クリップのフォローアクション (決めた長さだけ鳴ったあとにすること) を、画面から変えるときの Command と、画面での読み方。DOM に依存しない。
import type {
  Clip,
  ClipId,
  ClipRef,
  ClipSummary,
  FollowAction,
  FollowDeed,
  FollowUnit,
  Project,
  Track,
} from "../types";
import type { Intent, ScreenCommand } from "./action";
import type { ClipTarget } from "./rollDrag";
import type { Direction } from "./trackCommands";

export const FOLLOW_UNITS = ["loops", "beats", "bars"] as const;
export const FOLLOW_UNIT_LABELS: Readonly<Record<FollowUnit, string>> = { loops: "回", beats: "拍", bars: "小節" };

type Plain = Exclude<FollowDeed<ClipId>["type"], "clip">;
/** 欄で選べるもの。クリップの名指しは `clip:17`。 */
export type DeedChoice = Plain | `clip:${number}`;
/** フォローアクションがないこと。A の欄だけにある。 */
export type ActionChoice = "none" | DeedChoice;

const PLAIN: Readonly<Record<Plain, string>> = {
  nothing: "続ける",
  again: "頭から",
  stop: "止める",
  next: "次へ",
  previous: "前へ",
  first: "最初へ",
  last: "最後へ",
  any: "どれか",
  other: "ほかのどれか",
};
const PLAINS = ["nothing", "again", "stop", "next", "previous", "first", "last", "any", "other"] as const;

/** 選択肢 1 つ。 */
interface Option {
  value: DeedChoice;
  label: string;
  deed: FollowDeed<ClipRef>;
}

/** すること。決まったもののあとに、同じトラックのクリップが、シーンの順に並ぶ。 */
const optionsOf = (track: Track): Option[] => [
  ...PLAINS.map((type) => ({ value: type, label: PLAIN[type], deed: { type } })),
  ...track.clips.flatMap((clip, index): Option[] =>
    clip === null
      ? []
      : [
          {
            value: `clip:${clip.id}`,
            // 名前は重なってよいので、シーンの番号も出す。
            label: `→ ${index + 1} ${clip.name}`,
            deed: { type: "clip", clip: { clip: clip.id } },
          },
        ],
  ),
];

/** 欄に出す選択肢と、その名前。 */
export function deedChoices(track: Track): { options: DeedChoice[]; labels: Record<DeedChoice, string> } {
  const all = optionsOf(track);
  const labels: Record<DeedChoice, string> = { ...PLAIN };
  for (const { value, label } of all) labels[value] = label;
  return { options: all.map(({ value }) => value), labels };
}

const choiceOf = (deed: FollowDeed<ClipId>): DeedChoice => (deed.type === "clip" ? `clip:${deed.clip}` : deed.type);

/** 欄がいま選んでいるもの。 */
export const actionChoice = (follow: FollowAction | undefined): ActionChoice =>
  follow === undefined ? "none" : choiceOf(follow.a);
export const otherChoice = (follow: FollowAction): DeedChoice => choiceOf(follow.b);

/** A になる割合 (%)。 */
export const chanceOf = ({ chance_a: a, chance_b: b }: FollowAction): number => Math.round((100 * a) / (a + b));

/** 割合の 1 段 (%)。 */
const CHANCE_STEP = 10;

/** 何も決めていないクリップに、することを選んだときの、残りの値: 1 回ごとに、いつも A。 */
const NEW: FollowAction = {
  count: 1,
  unit: "loops",
  a: { type: "next" },
  chance_a: 100,
  b: { type: "nothing" },
  chance_b: 0,
};

const at = ({ track, clip }: ClipTarget) => ({ track: { id: track }, scene: { clip } });

const byRef = (deed: FollowDeed<ClipId>): FollowDeed<ClipRef> =>
  deed.type === "clip" ? { type: "clip", clip: { clip: deed.clip } } : deed;

/** 送る直前の中身から、変わったところだけを替えた設定を送る。対象か、設定か、選んだクリップがもうなければ、送らない。 */
const changed =
  (
    target: ClipTarget,
    change: (now: FollowAction, track: Track) => Partial<Written> | null,
    start?: FollowAction,
  ): Intent =>
  (project: Project) => {
    const track = project.tracks.find(({ id }) => id === target.track);
    const clip = track?.clips.find((own) => own?.id === target.clip);
    const now = clip?.launch.follow ?? start;
    if (!track || !clip || now === undefined) return null;
    const fields = change(now, track);
    if (fields === null) return null;
    return { type: "clip_set_follow", ...at(target), ...now, a: byRef(now.a), b: byRef(now.b), ...fields };
  };

interface Written extends Omit<FollowAction, "a" | "b"> {
  a: FollowDeed<ClipRef>;
  b: FollowDeed<ClipRef>;
}

const deedOf = (track: Track, choice: DeedChoice) => optionsOf(track).find(({ value }) => value === choice)?.deed;

/** フォローアクションをなくす。 */
export const clearFollow = (target: ClipTarget): ScreenCommand => ({ type: "clip_clear_follow", ...at(target) });

/** A (すること) を選ぶ。まだ何も決めていなければ、1 回ごとに。 */
export const setFollowAction = (target: ClipTarget, choice: DeedChoice): Intent =>
  changed(
    target,
    (_now, track) => {
      const a = deedOf(track, choice);
      return a ? { a } : null;
    },
    NEW,
  );

/** B (A にならなかったときにすること) を選ぶ。 */
export const setFollowOther = (target: ClipTarget, choice: DeedChoice): Intent =>
  changed(target, (_now, track) => {
    const b = deedOf(track, choice);
    return b ? { b } : null;
  });

export const setFollowUnit = (target: ClipTarget, unit: FollowUnit): Intent => changed(target, () => ({ unit }));

/** 間隔を 1 動かす (多すぎれば、アプリが断る)。1 より下は、送らない。 */
export const stepFollowCount = (target: ClipTarget, direction: Direction): Intent =>
  changed(target, ({ count }) => (count + direction < 1 ? null : { count: count + direction }));

/** A になる割合を 10 % 動かす (0 % から 100 % まで。端の外へは、送らない)。CLI の重みは、合わせて 100 になる 2 つの数で送る。 */
export const stepFollowChance = (target: ClipTarget, direction: Direction): Intent =>
  changed(target, (now) => {
    const from = chanceOf(now) / CHANCE_STEP;
    // 10 の倍数でなければ、まず動かす向きの、隣の倍数へ。
    const to = (direction > 0 ? Math.floor(from) + 1 : Math.ceil(from) - 1) * CHANCE_STEP;
    return to < 0 || to > 100 ? null : { chance_a: to, chance_b: 100 - to };
  });

/** スロットの説明に足す言葉。フォローアクションがなければ空。 */
export function followWords(track: Track, clip: Clip | ClipSummary): string {
  const { follow } = clip.launch;
  if (follow === undefined) return "";
  const { labels } = deedChoices(track);
  const named = (deed: FollowDeed<ClipId>) => labels[choiceOf(deed)];
  const chance = chanceOf(follow);
  const deeds = [
    ...(chance > 0 ? [`${named(follow.a)}${chance < 100 ? ` ${chance}%` : ""}`] : []),
    ...(chance < 100 ? [`${named(follow.b)}${chance > 0 ? ` ${100 - chance}%` : ""}`] : []),
  ];
  return `${follow.count} ${FOLLOW_UNIT_LABELS[follow.unit]}ごとに ${deeds.join(" / ")}`;
}
