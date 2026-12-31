// 置いてあるテイク (録った音の元) の一覧: 読む・スロットに入れる・捨てる依頼と、行の言葉。React にも Tauri にも依存しない。
//
// aoto は、頼まれるまでテイクを消さない。捨てるときは、どのテイクかを見せて尋ねる: 元に戻せない。
import type { QuantizeGrid, StoredTake, StoredTakeState, TakeList, TakeTurn, View } from "../types";
import type { DialogOperations, DialogView } from "./closeDialog";
import { formatBytes } from "./bytes";
import { formatWhen } from "./recoveryDialog";
import { believedOf, expecting, type DocumentRequest, type OutsideRequest } from "./request";
import { lengthText, soundNotes } from "./recordingText";
import { openEmpty, slotIds, type Slot } from "./slots";

export const TAKE_LIST: OutsideRequest = { op: "take_list" };

/** スロット `at` に録音を始める。何を録るか (入力の音か、弾いた音か) は、トラックが決める。`quantize` は、弾いた音を寄せる格子。 */
export const recordRequest = (seen: View, at: Slot, quantize?: QuantizeGrid): DocumentRequest => ({
  op: "record_start",
  slot: slotIds(at),
  ...(quantize && { quantize }),
  ...expecting(believedOf(seen)),
});

/** テイクについての操作。`take` は、押したときに見ていた名前 (使い回されない)。`lap` は、クリップにする周の番号。 */
export type TakeAim =
  { op: "take_recover"; take: string; at: Slot; lap?: number | undefined } | { op: "take_discard"; take: string };

export const takeRequest = (aim: TakeAim, seen: View): DocumentRequest => {
  const expected = expecting(believedOf(seen));
  return aim.op === "take_recover"
    ? {
        op: aim.op,
        take: aim.take,
        slot: slotIds(aim.at),
        ...(aim.lap !== undefined && { lap: aim.lap }),
        ...expected,
      }
    : { op: aim.op, take: aim.take, ...expected };
};

const STATES: Readonly<Record<StoredTakeState, string>> = {
  recording: "録音中",
  interrupted: "途中で切れた録音",
  finished: "クリップにしていない",
  published: "クリップにした",
  abandoned: "途中でやめた",
};

/** テイクの中の 1 周。 */
export interface LapRow {
  number: number;
  /** 何周めか・どれだけ・知っておくこと。 */
  detail: string;
}

/** 一覧の 1 行。 */
export interface TakeRow {
  take: string;
  /** 一覧の中で、ただ 1 つの名前: 録り始めた時刻 (秒まで) と、トラックとシーン。行・ボタン・尋ねる文で、同じもの。 */
  name: string;
  /** どれだけ・いまの状態。 */
  detail: string;
  notes: string[];
  /** 触ってよいか (録っている途中のものは、入れることも捨てることもできない)。 */
  free: boolean;
  /** 選べる周。1 周しかないか、分からなければ、選ぶものがないので空。多ければ、新しいものだけ。 */
  laps: LapRow[];
  /** 周の数 (並べていないものも)。 */
  lapCount: number;
  /** 並べていない周があれば、その数と、選び方。 */
  unlisted: string | null;
}

/** 読めなかったテイクの行。中身は分からないが、捨てることはできる。 */
export interface UnreadableRow {
  take: string;
  problem: string;
}

export interface TakeRows {
  /** 新しいものが先。 */
  takes: TakeRow[];
  unreadable: UnreadableRow[];
  /** 数と、ディスクの上の大きさの合計。 */
  total: string;
}

const channelsText = (channels: number): string => (channels === 1 ? "モノラル" : "ステレオ");

const began = ({ started_ms: ms }: StoredTake): string =>
  `${formatWhen(ms)}:${String(new Date(ms).getSeconds()).padStart(2, "0")}`;

/**
 * テイクの名前。見分けるところ (時刻) を先に書く: 長い名前が … で切れても残る。同じ秒に始まったものがほかにあれば
 * (時計が戻った・別の起動)、ID も書く。
 */
function nameOf(stored: StoredTake, all: readonly StoredTake[]): string {
  const when = began(stored);
  const alone = all.every((other) => other.take === stored.take || began(other) !== when);
  return `${when}${alone ? "" : ` (${stored.take})`} · ${stored.track_name} › ${stored.scene_name}`;
}

/** 並べる周の数。一度に描く行は、これくらいまでなら、開くのを待たせない (2,000 行で 60 ms、29,000 行では 0.9 秒だった)。 */
const MOST_LAPS = 1000;

const unlistedText = (take: string, count: number): string | null =>
  count > MOST_LAPS
    ? `1〜${count - MOST_LAPS} 周めは、並べていません。aoto --live take-recover ${take} <TRACK> <SCENE> --lap <番号> で入れられます`
    : null;

const lapRow = ({ number, frames, complete }: TakeTurn, usual: number | undefined, rate: number): LapRow => ({
  number,
  detail: [
    `${number} 周め`,
    lengthText(frames, rate),
    ...(complete ? [] : ["途中まで"]),
    ...(number === usual ? ["選ばなければ、これが入ります"] : []),
  ].join(" · "),
});

/** 開いているテイク `take` の周。無ければ空。 */
export const lapsOf = (rows: readonly TakeRow[], take: string | null): readonly LapRow[] =>
  rows.find((row) => row.take === take)?.laps ?? [];

function rowOf(stored: StoredTake, all: readonly StoredTake[]): TakeRow {
  const { take, state, frames, sample_rate: rate, channels, gaps, summary, unexplained, laps } = stored;
  const facts = [lengthText(frames, rate), channelsText(channels), STATES[state]];
  return {
    take,
    name: nameOf(stored, all),
    detail: facts.join(" · "),
    notes: [
      ...soundNotes(gaps, summary, rate),
      ...(unexplained ? ["記録が欠けているので、ほかにも無音のところがあるかもしれません"] : []),
    ],
    free: state !== "recording",
    lapCount: laps.length,
    unlisted: unlistedText(take, laps.length),
    laps: laps.length > 1 ? laps.slice(-MOST_LAPS).map((lap) => lapRow(lap, summary?.clip?.number, rate)) : [],
  };
}

// oxlint-disable-next-line unicorn/no-array-reverse -- 逆にするのは、ここで作った写し。toReversed は、tsconfig の lib (ES2022) にまだ無い
const newestFirst = (takes: readonly StoredTake[]): TakeRow[] => takes.map((stored) => rowOf(stored, takes)).reverse();

export const takeRows = ({ takes, unreadable, bytes }: TakeList): TakeRows => ({
  takes: newestFirst(takes),
  unreadable: unreadable.map(({ take, problem, bytes: size }) => ({
    take,
    problem: `読めません (${formatBytes(size)}): ${problem}`,
  })),
  total: `${takes.length + unreadable.length} 件、合計 ${formatBytes(bytes)}。捨てるまで、消えません。`,
});

/** 選んである、テイクを入れられる空のスロットと、その名前。無ければ null。 */
export function landing({ project }: View, selected: Slot | null): { at: Slot; name: string } | null {
  const empty = openEmpty(project, selected);
  if (empty === null) return null;
  const { track, slot } = empty;
  return { at: { track: track.id, scene: slot.scene.id }, name: `${track.name} › シーン ${slot.number}` };
}

/** 捨ててよいかを尋ねているテイク。 */
export interface Discarding {
  take: string;
  /** どのテイクか (名前、どれだけ)。 */
  what: string;
}

/** 行のテイクを捨ててよいかの、尋ね。 */
export const discarding = (list: TakeList, take: string): Discarding | null => {
  const rows = takeRows(list);
  const row = rows.takes.find((one) => one.take === take);
  if (row !== undefined) return row.free ? { take, what: `${row.name} (${row.detail})` } : null;
  const broken = rows.unreadable.find((one) => one.take === take);
  return broken === undefined ? null : { take, what: `${take} — ${broken.problem}` };
};

/** 尋ねているテイクが、一覧に同じ姿で残っているか。替わっていたら、その答えは別のものについてのもの。 */
export const stillAsked = (held: Discarding, list: TakeList | null): Discarding | null =>
  list !== null && discarding(list, held.take)?.what === held.what ? held : null;

type DiscardChoice = "back" | "discard";
export const DISCARD_OPERATIONS: DialogOperations<DiscardChoice> = { back: "cancel", discard: "take_discard" };

/** 捨てる前の確認。既定 (Enter) は、何も失わない「戻る」。 */
export const discardDialog = ({ what }: Discarding): DialogView<DiscardChoice> => ({
  title: "このテイクを捨てますか?",
  lines: [
    what,
    "録った音の元を、ディスクから消します。元には戻せません。",
    "もうクリップにしてあれば、そのクリップの音は消えません。",
  ],
  error: null,
  buttons: [
    { choice: "back", label: "戻る", primary: true },
    { choice: "discard", label: "捨てる", primary: false },
  ],
  escape: "back",
});
