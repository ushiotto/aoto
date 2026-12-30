// 見つけた音を、長さ・サンプリングレート・チャンネル数で絞る: 選べるものと、依頼に書く条件。
import type { SoundQuery } from "../types";

interface Choice {
  label: string;
  query: Omit<SoundQuery, "words">;
}
type Choices = Readonly<Record<string, Choice>>;

/** 絞らない。 */
const ALL = "all";

/** 絞る項目と、選べるもの。もっと細かい条件は CLI (`aoto sound-search`)。境目の長さの音は、両方に入る。 */
export const FILTERS = {
  length: {
    [ALL]: { label: "長さ", query: {} },
    one: { label: "1 秒まで", query: { max_seconds: 1 } },
    five: { label: "1〜5 秒", query: { min_seconds: 1, max_seconds: 5 } },
    half: { label: "5〜30 秒", query: { min_seconds: 5, max_seconds: 30 } },
    long: { label: "30 秒から", query: { min_seconds: 30 } },
  },
  rate: {
    [ALL]: { label: "レート", query: {} },
    r44: { label: "44.1 kHz", query: { sample_rate: 44_100 } },
    r48: { label: "48 kHz", query: { sample_rate: 48_000 } },
    r88: { label: "88.2 kHz", query: { sample_rate: 88_200 } },
    r96: { label: "96 kHz", query: { sample_rate: 96_000 } },
  },
  channels: {
    [ALL]: { label: "チャンネル", query: {} },
    mono: { label: "モノラル", query: { channels: 1 } },
    stereo: { label: "ステレオ", query: { channels: 2 } },
  },
} as const satisfies Record<string, Choices>;

export type FilterName = keyof typeof FILTERS;
export const FILTER_NAMES = ["length", "rate", "channels"] as const satisfies readonly FilterName[];
/** 項目の、読み上げの名前。 */
export const FILTER_LABELS: Readonly<Record<FilterName, string>> = {
  length: "長さで絞る",
  rate: "サンプリングレートで絞る",
  channels: "チャンネル数で絞る",
};

/** 項目ごとに、選んでいるものの名前。 */
export type SoundFilter = Readonly<Record<FilterName, string>>;
export const UNFILTERED: SoundFilter = { length: ALL, rate: ALL, channels: ALL };

const choicesOf = (name: FilterName): Choices => FILTERS[name];

/** 依頼に書く条件。 */
export const filterQuery = ({ length, rate, channels }: SoundFilter): Choice["query"] => ({
  ...choicesOf("length")[length]?.query,
  ...choicesOf("rate")[rate]?.query,
  ...choicesOf("channels")[channels]?.query,
});

/** その項目で、絞っているか。 */
export const isOn = (filter: SoundFilter, name: FilterName): boolean => filter[name] !== ALL;
export const isFiltered = (filter: SoundFilter): boolean => FILTER_NAMES.some((name) => isOn(filter, name));
