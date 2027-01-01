// 書き出した結果を、書き出しの帯の知らせの文にする。
import type { Asset, ExportFormat, ExportReport, SampleState, StemReport, StemsReport } from "../types";
import { fileName } from "./cli";
import { assetIn } from "./soundIndex";

/** 終わった書き出し。 */
export interface Exported {
  out: string;
  format: ExportFormat;
  report: ExportReport;
  /** 使えず、無音で書き出した音と表の、名前。 */
  left?: readonly string[];
  /** 上限に入らず、少しずつ読んで書き出した音の、名前。 */
  streamed?: readonly string[];
}

/** 途中で通らなくなった書き出し。 */
export interface Unexported {
  out: string;
  why: string;
}

export interface ExportNews {
  /** 何を書いたか (`song.wav を書き出しました · 1:04.5 · ピーク -3.2 dB`)。 */
  text: string;
  /** 知っておくこと。無ければ空。 */
  notes: string[];
  /** 気をつけること。無ければ空。 */
  warnings: string[];
}

/** 長さ (`1:04.5`)。 */
export function formatLength(seconds: number): string {
  const tenths = Math.round(seconds * 10);
  const rest = tenths % 600;
  return `${Math.floor(tenths / 600)}:${String(Math.floor(rest / 10)).padStart(2, "0")}.${rest % 10}`;
}

const db = (value: number) => `${value.toFixed(1)} dB`;

/** ミックスの大きさ (`ピーク -3.2 dB (True Peak -2.9 dBTP) · -10.9 LUFS (幅 6.2 LU)`)。測れなかったものは言わない。 */
function sizes({ peak_db: peak, true_peak_db: between, lufs, loudness_range: range }: ExportReport): string[] {
  if (peak === null) return ["無音"];
  return [
    `ピーク ${db(peak)}${between === null ? "" : ` (True Peak ${between.toFixed(1)} dBTP)`}`,
    ...(lufs === null ? [] : [`${lufs.toFixed(1)} LUFS${range === null ? "" : ` (幅 ${range.toFixed(1)} LU)`}`]),
  ];
}

/** 正規化で掛けたゲイン (`+3.2 dB`)。 */
const gained = (value: number) => `ゲイン ${value > 0 ? "+" : ""}${db(value)}`;

/** 0 dB を超えた値が、ファイルでどうなったか。 */
const loud = (over: number, format: ExportFormat): string =>
  format === "f32"
    ? `0 dB を超えた値が ${over} 個 (f32 なので、ファイルにはそのまま入っています)`
    : `0 dB を超えた値が ${over} 個 (${format} では、0 dB で切れて、音が割れています)`;

/** 名前を挙げるステムと、使えなかった音の数。残りは、数だけ言う (トラックは 64 本まである)。 */
const NAMED = 3;

/** `01 Kick、02 Bass、03 Lead ほか 2 本`。 */
function named(files: readonly StemReport[]): string {
  const names = files.slice(0, NAMED).map(({ file }) => file.replace(/\.wav$/u, ""));
  const rest = files.length - names.length;
  return `${names.join("、")}${rest > 0 ? ` ほか ${rest} 本` : ""}`;
}

/** 頼んだ LUFS に届かなかったこと (1 桁めに出るなら) と、サンプルのあいだだけで 0 dB を超えること。 */
function limitNotes({ short_lu: short, true_peak_db: between, samples_over_0db: over }: ExportReport): string[] {
  return [
    ...(short === undefined || short < 0.05
      ? []
      : [`ピークが先に届いたので、頼んだ LUFS より ${short.toFixed(1)} LU 小さくなっています`]),
    ...(over === 0 && between !== null && between > 0
      ? ["サンプルのあいだで 0 dB を超えています (再生する機器で割れることがあります)"]
      : []),
  ];
}

function stemWarnings({ files }: StemsReport, format: ExportFormat): string[] {
  const over = files.filter(({ samples_over_0db: count }) => count > 0);
  const cut = files.filter(({ cut_off_db: level }) => level !== undefined);
  return [
    ...(over.length === 0
      ? []
      : [
          format === "f32"
            ? `0 dB を超えたステム: ${named(over)} (f32 なので、そのまま入っています)`
            : `音が割れているステム: ${named(over)} (${format} では、0 dB で切れます)`,
        ]),
    ...(cut.length === 0 ? [] : [`終わりで音が切れているステム: ${named(cut)}`]),
  ];
}

function stemNotes({ files, mastered }: StemsReport): string[] {
  const silenced = files.filter((one) => one.silenced !== undefined);
  return [
    ...(silenced.length === 0 ? [] : [`ミュート・オフ・ソロのために無音のステム: ${named(silenced)}`]),
    ...(mastered ? ["ステムを足しても、マスターの音量とデバイスのぶん、ミックスとは違います"] : []),
  ];
}

/** 無音で書き出したか。 */
const isSilent = ({ state }: SampleState): boolean => state !== "ready" && state !== "streamed";
const isStreamed = ({ state }: SampleState): boolean => state === "streamed";

/**
 * 書き出しの答え `report` で、使えなかった音と表 (`left`) と、少しずつ読んだ音 (`streamed`) の名前 (同じファイルは 1 度だけ)。
 * `assets` は、書き出した文書のもの。
 */
export function namedIn(
  { samples = [] }: ExportReport,
  assets: readonly Asset[] = [],
): Required<Pick<Exported, "left" | "streamed">> {
  const names = (wanted: (state: SampleState) => boolean) =>
    Array.from(
      new Set(samples.filter((own) => wanted(own)).flatMap(({ asset }) => assetIn(assets, asset)?.source.name ?? [])),
    );
  return { left: names(isSilent), streamed: names(isStreamed) };
}

/** `: a.wav、b.wav など`。名前が分からなければ、空。 */
function listed(names: readonly string[]): string {
  const shown = names.slice(0, NAMED).join("、");
  const told = names.length > NAMED ? `${shown} など` : shown;
  return told === "" ? "" : `: ${told}`;
}

/** 使えなかった音を言う。`names` は、分かっている名前。 */
const silentText = (count: number, names: readonly string[]): string =>
  `使えない音が ${count} 個 (無音で書き出しました)${listed(names)}`;

/** 画面では「上限を超えた」ので鳴らない音が、書き出しには入っていることを言う。 */
export const streamedText = (count: number, names: readonly string[]): string =>
  `画面では上限を超えて鳴らない音 ${count} 個も、少しずつ読んで入れました${listed(names)}`;

export function exportNews(end: Exported | Unexported): ExportNews {
  if ("why" in end) return { text: `${fileName(end.out)} を書き出せませんでした`, notes: [], warnings: [end.why] };
  const { out, format, report, left = [], streamed = [] } = end;
  const { stems } = report;
  const mix = stems === undefined ? "" : "ミックス: ";
  const { samples_over_0db: over, cut_off_db: cut, samples = [] } = report;
  const silent = samples.filter((own) => isSilent(own)).length;
  const long = samples.filter((own) => isStreamed(own)).length;
  return {
    text: [
      `${fileName(out)} を書き出しました`,
      ...(stems === undefined ? [] : [`ミックスとステム ${stems.files.length} 本`]),
      formatLength(report.seconds),
      ...sizes(report),
      ...(report.gain_db === undefined ? [] : [gained(report.gain_db)]),
    ].join(" · "),
    notes: [
      ...limitNotes(report),
      ...(long > 0 ? [streamedText(long, streamed)] : []),
      ...(stems === undefined ? [] : stemNotes(stems)),
    ],
    warnings: [
      ...(over > 0 ? [`${mix}${loud(over, format)}`] : []),
      ...(cut === undefined ? [] : [`${mix}終わりで音が切れています (${db(cut)})`]),
      ...(stems === undefined ? [] : stemWarnings(stems, format)),
      ...(silent > 0 ? [silentText(silent, left)] : []),
    ],
  };
}
