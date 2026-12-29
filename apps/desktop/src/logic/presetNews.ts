// プリセットの操作の、結果と待ち。押した欄と文書に結びつけておき、ほかの欄には出さない。
import type { DocumentId } from "../types";
import { shownName } from "./presetName";
import type { PresetAim } from "./presetTrail";

/** 結果を出すところ: 文書と、その中の欄。 */
export type NewsPlace = string;

function partOf({ device, rack, into }: PresetAim): string {
  if (into !== undefined) return into === "end" ? "into end" : `into ${into.chain}`;
  return rack === undefined ? String(device ?? "chain") : `rack ${rack}`;
}

/** プリセットの欄 (当てる先) か、ライブラリのフォルダの面。 */
export const newsPlace = (document: DocumentId, aim: PresetAim | "folder"): NewsPlace =>
  aim === "folder" ? `${document} folder` : `${document} ${aim.host} ${partOf(aim)}`;

/** 操作 1 つの結果。`bad` なら、通らなかった理由。`texts` の 1 つめがしたことで、続くのは、知っておくこと。 */
export interface PresetResult {
  id: number;
  bad: boolean;
  texts: readonly string[];
}

export type PresetNews = ReadonlyMap<NewsPlace, readonly PresetResult[]>;

/**
 * `at` に `result` を出す。前の結果が出たときにもう待っていたもの (`continued`) なら、前の結果のうち、知っておくことのあるものと、
 * 通らなかった理由を残す: 続けて押したものが、消えたエンベロープや止まった理由を、読む前に隠さない。
 */
export function told(news: PresetNews, at: NewsPlace, result: PresetResult, continued: boolean): PresetNews {
  const before = continued ? (news.get(at) ?? []) : [];
  return new Map(news).set(at, [...before.filter(({ bad, texts }) => bad || texts.length > 1), result]);
}

/** `at` の結果を片づける。 */
export function cleared(news: PresetNews, at: NewsPlace): PresetNews {
  if (!news.has(at)) return news;
  const rest = new Map(news);
  rest.delete(at);
  return rest;
}

/** 当てるのを待っているもの 1 つ。 */
export interface WaitingLoad {
  id: number;
  at: NewsPlace;
  name: string;
}

/** `at` で当てているものと、うしろで待っている数の言葉。無ければ null。 */
export function waitingText(waiting: readonly WaitingLoad[], at: NewsPlace): string | null {
  const [first, ...rest] = waiting.filter((load) => load.at === at);
  if (first === undefined) return null;
  return `「${shownName(first.name)}」を当てています${rest.length === 0 ? "" : ` (あと ${rest.length} 件)`}…`;
}
