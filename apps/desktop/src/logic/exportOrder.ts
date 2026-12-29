// 書き出しの欄で選んだことと、それから作る注文 (`aoto --live render` と同じもの)。React にも Tauri にも依存しない。
import type {
  DocumentId,
  ExportFormat,
  ExportOrder,
  ExportTail,
  ExportWhat,
  Job,
  SceneId,
  SongPosition,
  Span,
  TimeSignature,
  View,
} from "../types";
import type { OutsideRequest } from "./request";
import { formatPosition } from "./transport";

export const WHATS = ["song", "scene", "playing"] as const;
export type What = (typeof WHATS)[number];
export const TAILS = ["none", "silent", "seconds"] as const;
export type TailChoice = (typeof TAILS)[number];
export const FORMATS = ["f32", "i24", "i16"] as const satisfies readonly ExportFormat[];
export const RATES = ["44100", "48000", "88200", "96000"] as const;
export type Rate = (typeof RATES)[number];

/** 書き出しの欄で選んだこと。アプリが動いているあいだだけ覚え、プロジェクトにもファイルにも入れない。 */
export interface ExportChoices {
  what: What;
  /** シーンと、鳴っているものの長さ (小節)。 */
  bars: number;
  /** 選んだシーン。null なら、選んであるスロットのシーン ({@link sceneIn})。 */
  scene: SceneId | null;
  /** `scene`・`from`・`to` が、どの文書のことか。ほかの文書では、使わない ({@link choicesIn})。 */
  document: DocumentId | null;
  /** 曲の範囲。null の側は、曲の頭・終わりまで。 */
  from: SongPosition | null;
  to: SongPosition | null;
  tail: TailChoice;
  /** `seconds` で足す長さ (秒)。 */
  seconds: number;
  /** `silent` で、鳴りやまないものを切るまでの長さ (秒)。 */
  limit: number;
  format: ExportFormat;
  /** null なら、開いている出力と同じ ({@link rateOf})。 */
  rate: Rate | null;
  click: boolean;
  /** ミックスのほかに、トラックごとのファイル (ステム) も書くか。保存先は、新しいフォルダになる。 */
  stems: boolean;
  /** ミックスのピークを `peak` にそろえるか。 */
  normalize: boolean;
  /** そろえる先のピーク (dBFS)。 */
  peak: number;
  /** 丸めに、ディザーを掛けるか。24・16 bit のときだけ使う ({@link rounds})。 */
  dither: boolean;
}

/** 値を丸めて書く形か。ディザーは、丸めるときだけ意味がある。 */
export const rounds = (format: ExportFormat): boolean => format !== "f32";

/** CLI の、何も付けないときと同じ (`aoto render --help`)。 */
export const FIRST_CHOICES: ExportChoices = {
  what: "song",
  bars: 4,
  scene: null,
  document: null,
  from: null,
  to: null,
  tail: "none",
  seconds: 2,
  limit: 60,
  format: "f32",
  rate: null,
  click: false,
  stems: false,
  normalize: false,
  peak: -1,
  dither: false,
};

/** 書き出すレート: 選んだもの。選んでいなければ、開いている出力のレート (選べるものでなければ 48 kHz)。 */
export const rateOf = ({ rate }: ExportChoices, output: number | null): Rate =>
  rate ?? RATES.find((one) => Number(one) === output) ?? "48000";

/** 文書 `document` を前にした、選んだこと。別の文書のシーンと範囲は、忘れる。 */
export const choicesIn = (choices: ExportChoices, document: DocumentId): ExportChoices =>
  choices.document === document ? choices : { ...choices, document, scene: null, from: null, to: null };

/** 書き出すシーン: 選んだもの。無ければ、選んであるスロットのシーンか、1 つめ。 */
export function sceneIn({ scene }: ExportChoices, selected: SceneId | null, { project }: View): SceneId | null {
  const has = (id: SceneId | null) => id !== null && project.scenes.some((one) => one.id === id);
  if (has(scene)) return scene;
  return has(selected) ? selected : (project.scenes[0]?.id ?? null);
}

/** 欄に出す、曲の位置。決めていなければ空。 */
export function positionText(at: SongPosition | null, signature: TimeSignature): string {
  if (at === null) return "";
  return typeof at === "number"
    ? formatPosition(at, signature)
    : `${at.bar}:${at.beat}:${String(at.tick).padStart(3, "0")}`;
}

/**
 * 書き出しを始められない理由。保存先を尋ねる前に出す。無ければ null (ほかのことは、アプリが確かめる)。
 * `running` は、進んでいる書き出し: 知らせだけで替わるので、表示ではなく、画面の状態 (src/logic/aside.ts) のもの。
 */
export function unready({ what, to }: ExportChoices, { project, runtime }: View, running: Job | null): string | null {
  if (running !== null) return "ほかの書き出しが進んでいます。終わるのを待つか、やめてから始めてください";
  if (what === "playing" && !runtime.requests.some(({ action }) => action.type === "start"))
    return "何も鳴っていません。クリップかシーンを起動するか、ほかのものを選んでください";
  if (
    what === "song" &&
    to === null &&
    project.tracks.every(({ song }) => song?.placements?.length === 0 || song === undefined)
  )
    return "曲が空です。クリップを曲に置くか、ほかのものを選んでください";
  return null;
}

/** ループの範囲を、曲の範囲にする。 */
export const fromLoop = ({ start, end }: Span): Pick<ExportChoices, "from" | "to"> => ({ from: start, to: end });

function whatOf({ what, bars, from, to }: ExportChoices, scene: SceneId | null): ExportWhat | null {
  switch (what) {
    case "song":
      return { type: "song", ...(from !== null && { from }), ...(to !== null && { to }) };
    case "scene":
      return scene === null ? null : { type: "launched", scene: { id: scene }, bars };
    case "playing":
      return { type: "playing", bars };
    default:
      return what satisfies never;
  }
}

function tailOf({ tail, seconds, limit }: ExportChoices): ExportTail | null {
  switch (tail) {
    case "none":
      return null;
    case "silent":
      return { type: "silent", limit };
    case "seconds":
      return { type: "seconds", seconds };
    default:
      return tail satisfies never;
  }
}

/** 選んだことを、`out` への注文にする。書き出すシーンが選ばれていなければ null。範囲や長さは、アプリが確かめる。 */
export function exportOrder(
  choices: ExportChoices,
  { scene, rate }: { scene: SceneId | null; rate: Rate },
  out: string,
): ExportOrder | null {
  const what = whatOf(choices, scene);
  if (what === null) return null;
  const tail = tailOf(choices);
  return {
    out,
    what,
    ...(tail !== null && { tail }),
    click: choices.click,
    sample_rate: Number(rate),
    format: choices.format,
    ...(choices.stems && { stems: true }),
    ...(choices.normalize && { normalize: choices.peak }),
    ...(choices.dither && rounds(choices.format) && { dither: true }),
  };
}

/** 注文を、依頼にする。 */
export const exportRequest = (order: ExportOrder): OutsideRequest => ({ op: "export", order });

/** 欄に打った小節数。1 以上の整数でなければ null。 */
export function parseBars(typed: string): number | null {
  const text = typed.trim();
  return /^\d{1,6}$/u.test(text) && Number(text) > 0 ? Number(text) : null;
}

/** 欄に打った秒数。0 より大きい数でなければ null。上限は、アプリが確かめる。 */
export function parseSeconds(typed: string): number | null {
  const text = typed.trim();
  return /^\d{1,6}(\.\d{1,3})?$/u.test(text) && Number(text) > 0 ? Number(text) : null;
}

/** 欄に打ったピーク (dBFS)。-60 から 0 までの数でなければ null。 */
export function parsePeak(typed: string): number | null {
  const text = typed.trim();
  const peak = /^-?\d{1,2}(\.\d{1,2})?$/u.test(text) ? Number(text) : Number.NaN;
  return peak >= -60 && peak <= 0 ? peak + 0 : null;
}

/** 保存先を選ぶ欄に、はじめに出す名前: プロジェクトの名前の `.wav`。ステムなら、` stems` の付いたフォルダ。 */
export function suggestedName(path: string | null, stems: boolean): string {
  const name = path === null ? "untitled" : path.replace(/\.aoto$/u, "");
  return `${name}${stems ? " stems" : ".wav"}`;
}
