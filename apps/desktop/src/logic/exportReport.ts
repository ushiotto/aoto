// 書き出した結果を、書き出しの帯の知らせの文にする。
import type { ExportFormat, ExportReport } from "../types";
import { fileName } from "./cli";

/** 終わった書き出し。 */
export interface Exported {
  out: string;
  format: ExportFormat;
  report: ExportReport;
}

/** 途中で通らなくなった書き出し。 */
export interface Unexported {
  out: string;
  why: string;
}

export interface ExportNews {
  /** 何を書いたか (`song.wav を書き出しました · 1:04.5 · ピーク -3.2 dB`)。 */
  text: string;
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

/** 0 dB を超えた値が、ファイルでどうなったか。 */
const loud = (over: number, format: ExportFormat): string =>
  format === "f32"
    ? `0 dB を超えた値が ${over} 個 (f32 なので、ファイルにはそのまま入っています)`
    : `0 dB を超えた値が ${over} 個 (${format} では、0 dB で切れて、音が割れています)`;

export function exportNews(end: Exported | Unexported): ExportNews {
  if ("why" in end) return { text: `${fileName(end.out)} を書き出せませんでした`, warnings: [end.why] };
  const { out, format, report } = end;
  const { peak_db: peak, samples_over_0db: over, cut_off_db: cut, samples = [], silent_song_lines: lines = 0 } = report;
  const silent = samples.filter(({ state }) => state !== "ready").length;
  return {
    text: [
      `${fileName(out)} を書き出しました`,
      formatLength(report.seconds),
      peak === null ? "無音" : `ピーク ${db(peak)}`,
    ].join(" · "),
    warnings: [
      ...(over > 0 ? [loud(over, format)] : []),
      ...(cut === undefined ? [] : [`終わりで音が切れています (${db(cut)})`]),
      ...(silent > 0 ? [`使えない音が ${silent} 個 (無音で書き出しました)`] : []),
      ...(lines > 0 ? [`曲の時間の線が ${lines} 本 (まだ鳴らないので、入っていません)`] : []),
    ],
  };
}
