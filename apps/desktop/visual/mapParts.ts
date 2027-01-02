// 機能地図 (docs/feature-map.md) の調査を、互いに独立な組に切り分け、結果を 1 つの表に組み立てる。
// 画面にもファイルにも触らない (読み書きは mapStore.ts、画面を操作するのは mapSurveys.ts)。
import type { Page } from "@playwright/test";
import type { OperationId } from "../src/logic/keymap";
import { formatFeatureMap, neverSent, type Region, type Row } from "./featureMap";

/** 1 つの組で調べる部品の数。部品が増えると、組の大きさではなく、組の数が増える。 */
export const SLICE = 10;
/** 1 つの組でしてよい操作の数 (表の行の数)。これを超えたら、組み立てが落ちる。 */
export const MAX_GESTURES = 32;

/** 部品 1 つ分の調査。 */
export type Item = () => Promise<Row[]>;

/** ひとつながりの調査。 */
export interface Survey {
  id: string;
  /** 1 つの組に入れる部品の数。 */
  size: number;
  /** 画面を開いて、調べる部品を順に返す。返しただけでは操作しない。 */
  items: (page: Page) => Promise<Item[]>;
}

/** 調査を切り分けた 1 組: `survey` の `of` 個の部品のうち、`from` 番めから `to` 番めの前まで (0 始まり)。 */
export interface Slice {
  id: string;
  survey: string;
  from: number;
  to: number;
  of: number;
}

/** この実行で調べる組のすべて。表に並べる順。 */
export interface Plan {
  /** 実行ごとに違う名前。 */
  run: string;
  slices: Slice[];
}

/** 1 組の結果。 */
export interface Part {
  run: string;
  slice: Slice;
  /** 実際に調べた部品の数。 */
  surveyed: number;
  rows: Row[];
}

/** `count` 個の部品を、`size` 個ずつに切り分ける。 */
export function slicesOf({ id, size }: Pick<Survey, "id" | "size">, count: number): Slice[] {
  if (count === 0) {
    throw new Error(
      `機能地図の調査 ${id} に当たる部品が、画面に 1 つもありません。部品を消したなら、その調査も消してください (visual/mapSurveys.ts から辿れます)。`,
    );
  }
  return Array.from({ length: Math.ceil(count / size) }, (_, index) => {
    const from = index * size;
    const to = Math.min(from + size, count);
    return { id: `${id}-${from + 1}-${to}`, survey: id, from, to, of: count };
  });
}

const sameSlice = (one: Slice, other: Slice) =>
  one.id === other.id &&
  one.survey === other.survey &&
  one.from === other.from &&
  one.to === other.to &&
  one.of === other.of;

const RERUN =
  "組だけ・最後の検査だけを選ばず、`scripts/check.sh visual` か `npx playwright test --project=map` で通してください";

/** 1 組の結果の、おかしなところ。 */
function problemsOf(plan: Plan, slice: Slice, parts: readonly Part[]): string[] {
  const [part, ...others] = parts.filter((candidate) => candidate.slice.id === slice.id);
  if (part === undefined) return [`${slice.id}: 結果がありません。${RERUN}。`];
  if (others.length > 0) return [`${slice.id}: 結果が ${others.length + 1} つあります。${RERUN}。`];
  if (part.run !== plan.run) return [`${slice.id}: 別の実行の結果です (古い)。${RERUN}。`];
  if (!sameSlice(part.slice, slice) || part.surveyed !== slice.to - slice.from)
    return [`${slice.id}: 計画と違う範囲を調べた結果です。${RERUN}。`];
  if (part.rows.length > MAX_GESTURES) {
    return [
      `${slice.id}: 1 つの組に操作が ${part.rows.length} 個あります (上限 ${MAX_GESTURES})。このまま増えると CI で時間切れになります。上限や timeout を上げずに、この調査の size (visual/mapParts.ts の SLICE か、その調査の size) を小さくして、組を分けてください。`,
    ];
  }
  return [];
}

/** 同じ部品の同じ操作を 1 行にまとめる (状態によって送るものが違えば、両方を並べる)。 */
function merge(rows: readonly Row[]): Row[] {
  const merged = new Map<string, Row>();
  for (const row of rows) {
    const key = [row.component, row.role, row.name, row.gesture].join("\n");
    const sends = [...(merged.get(key)?.sends ?? []), ...row.sends];
    merged.set(key, { ...row, sends: Array.from(new Set(sends)) });
  }
  return Array.from(merged.values());
}

/**
 * 組の結果を、計画の順 (終わった順でも、読んだ順でもない) につないで、機能地図を作る。
 * 計画どおりにそろっていなければ、表を作らずに投げる。
 */
export function assembleMap(plan: Plan, regions: Region[], parts: readonly Part[]): string {
  const planned = new Set(plan.slices.map((slice) => slice.id));
  const problems = [
    ...plan.slices.flatMap((slice) => problemsOf(plan, slice, parts)),
    ...parts.flatMap(({ slice }) => (planned.has(slice.id) ? [] : [`${slice.id}: 計画に無い結果です。${RERUN}。`])),
  ];
  if (plan.slices.length === 0) problems.push("計画に、調べる組が 1 つもありません。");
  if (problems.length > 0)
    throw new Error(
      ["機能地図を組み立てられません。調査の結果が、計画どおりにそろっていません。", ...problems].join("\n"),
    );

  const rows = merge(
    plan.slices.flatMap((slice) => parts.filter((part) => part.slice.id === slice.id).flatMap((part) => part.rows)),
  );
  const missing = neverSent(rows);
  if (missing.length > 0) {
    throw new Error(
      `画面から送れるはずの Command (src/cliOnly.ts に無いもの) のうち、機能地図のどの操作からも送られなかったものがあります: ${missing.join(", ")}。新しい操作がボタン・選択・スライダー以外 (ドラッグやキーなど) なら visual/mapSession.ts の gesturesOf / otherRows (デバイスチェーンの欄なら visual/mapChain.ts) に足し、特定の状態でしか出ないなら crates/aoto-harness/tests/gui_scripts.rs の map_* に、その状態を足してください。`,
    );
  }
  return formatFeatureMap(regions, rows);
}

/** 曲のいちばん上のトラックの、はじめの配置を選ぶ。前の行の調べで選んだものから、動かさない。 */
const PICK = ["Escape", "0", "ArrowDown"];

interface First {
  keys: readonly string[];
  reply?: readonly string[];
  gesture: string;
}

/** 押す前に要る準備: 操作の id → 先に、順に押すキー。`reply` は、押したあとに出る問いに答えるキー。`gesture` は、表に出す言葉。 */
const FIRST: Readonly<Partial<Record<OperationId, First>>> = {
  track_remove: { keys: [], reply: ["Shift+Tab", "Enter"], gesture: "トラックの名前にフォーカスを置いて押し、Yes" },
  scene_remove: { keys: [], reply: ["Shift+Tab", "Enter"], gesture: "シーンの番号にフォーカスを置いて押し、Yes" },
  placement_remove: { keys: [...PICK], gesture: "配置を選んで押す" },
  placement_duplicate: { keys: [...PICK, "Meta+d"], gesture: "配置を選んで押す (何かを切るなら、2 度)" },
  placement_split: { keys: [...PICK], gesture: "再生位置のある配置を選んで押す" },
  placement_step_left: {
    keys: [...PICK, "ArrowRight", "Alt+ArrowLeft"],
    gesture: "配置を選んで押す (何かを切るなら、2 度)",
  },
  placement_step_right: { keys: [...PICK, "Alt+ArrowRight"], gesture: "配置を選んで押す (何かを切るなら、2 度)" },
  placement_step_up: {
    keys: [...PICK, "ArrowDown", "Alt+ArrowUp"],
    gesture: "配置を選んで押す (何かを切るなら、2 度)",
  },
  placement_step_down: { keys: [...PICK, "ArrowRight"], gesture: "配置を選んで押す" },
  placement_end_left: { keys: [...PICK, "ArrowRight"], gesture: "配置を選んで押す" },
  placement_end_right: { keys: [...PICK, "Alt+Shift+ArrowRight"], gesture: "配置を選んで押す (何かを切るなら、2 度)" },
  placement_start_left: {
    keys: [...PICK, "ArrowRight", "Shift+Meta+ArrowLeft"],
    gesture: "配置を選んで押す (何かを切るなら、2 度)",
  },
  placement_start_right: { keys: [...PICK, "ArrowRight"], gesture: "配置を選んで押す" },
  song_time_remove: { keys: ["Meta+Shift+Backspace"], gesture: "何かを消すなら、2 度押す" },
  return_at_once: {
    keys: ["Tab", "Tab", "Tab", "Tab", "Tab", "Tab", "Tab"],
    gesture: "すべてを曲に戻すボタンへ Tab で移って押す",
  },
  scene_move_down: { keys: ["ArrowUp"], gesture: "上のシーンの番号にフォーカスを置いて押す" },
  table_range_step_left: { keys: ["ArrowRight", "ArrowRight"], gesture: "始まりを先へ動かしてから押す" },
  table_range_fine_left: { keys: ["ArrowRight", "ArrowRight"], gesture: "始まりを先へ動かしてから押す" },
  clip_create: { keys: ["ArrowDown"], gesture: "空のスロットを選んで押す" },
  envelope_step_left: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_right: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_up: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_down: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_fine_left: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_fine_right: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_fine_up: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_step_fine_down: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "点を選んで押す" },
  envelope_bend_up: { keys: ["Meta+ArrowRight"], gesture: "線のはじめの点を選んで押す" },
  envelope_bend_down: { keys: ["Meta+ArrowRight"], gesture: "線のはじめの点を選んで押す" },
  envelope_bend_fine_up: { keys: ["Meta+ArrowRight"], gesture: "線のはじめの点を選んで押す" },
  envelope_bend_fine_down: { keys: ["Meta+ArrowRight"], gesture: "線のはじめの点を選んで押す" },
  envelope_remove: { keys: ["Meta+ArrowRight"], gesture: "点を選んで押す" },
  warp_marker_step_left: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "ワープのマーカーを選んで押す" },
  warp_marker_step_right: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "ワープのマーカーを選んで押す" },
  warp_marker_step_fine_left: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "ワープのマーカーを選んで押す" },
  warp_marker_step_fine_right: {
    keys: ["Meta+ArrowRight", "Meta+ArrowRight"],
    gesture: "ワープのマーカーを選んで押す",
  },
  warp_marker_hop_left: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "ワープのマーカーを選んで押す" },
  warp_marker_hop_right: { keys: ["Meta+ArrowRight", "Meta+ArrowRight"], gesture: "ワープのマーカーを選んで押す" },
  warp_marker_remove: { keys: ["Meta+ArrowRight"], gesture: "ワープのマーカーを選んで押す" },
  note_quantize: { keys: [], gesture: "格子に乗っているノートにフォーカスを置いて押す" },
  note_reverse: { keys: ["Meta+a"], gesture: "⌘A のあとに押す" },
  note_invert: { keys: ["Meta+a"], gesture: "⌘A のあとに押す" },
  note_paste: { keys: ["Meta+c"], gesture: "⌘C のあとに押す" },
  clip_paste: { keys: ["Meta+c", "ArrowDown"], gesture: "⌘C のあと、空のスロットを選んで押す" },
};

const FIRSTS = new Map<string, First>(Object.entries(FIRST));
/** 操作 `id` のキーを押す前に要る準備。なければ undefined。 */
export const firstOf = (id: string): First | undefined => FIRSTS.get(id);
