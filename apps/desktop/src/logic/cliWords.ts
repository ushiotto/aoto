import { markHidden } from "./plainText";
import type { AudioChange, HandGrip, Request } from "../types";

const bytesOf = (letter: string) =>
  Array.from(new TextEncoder().encode(letter), (byte) => `\\x${byte.toString(16).padStart(2, "0")}`).join("");

/**
 * シェルが 1 語として読む形にする。見えない字は、見える書き方にする (zsh と bash の `$'…\x0a'`): 行を見て分かり、貼り付けても同じ語になる。
 */
export function quote(word: string): string {
  if (/^[\w.+\-/:]+$/u.test(word)) return word;
  const escaped = word.replaceAll(/[\\']/gu, String.raw`\$&`);
  const seen = markHidden(escaped, bytesOf);
  return seen === escaped ? `'${word.replaceAll("'", "'\\''")}'` : `$'${seen}'`;
}

/** `audio-set` のオプション。変える項目だけを書く (`--device default --sample-rate 96000 --buffer 256 --channels 3/4`)。 */
export function audioWords({ device, sample_rate: rate, buffer, pair, input = {} }: AudioChange): string[] {
  return [
    ...(device === undefined ? [] : ["--device", quote(device === "default" ? device : device.id)]),
    ...(rate === undefined ? [] : ["--sample-rate", rate === "default" ? rate : String(rate.hz)]),
    ...(buffer === undefined ? [] : ["--buffer", buffer === "default" ? buffer : String(buffer.frames)]),
    ...(pair === undefined ? [] : ["--channels", pair]),
    ...(input.device === undefined
      ? []
      : ["--input", quote(input.device === "default" ? input.device : input.device.id)]),
    ...(input.channels === undefined ? [] : ["--input-channels", input.channels]),
    ...(input.offset_frames === undefined ? [] : ["--record-offset", String(input.offset_frames)]),
  ];
}

/**
 * 引数 1 つを CLI の書き方にする。対象を ID で指す `{ id }` / `{ clip }` は `id:17` / `clip:17`、
 * 小節・拍・tick で書いた位置 `{ bar, beat, tick }` は `3:2:120`、フォローアクションですること `{ type }` はその名前
 * (クリップかシーンの名指しは、その指し方)、ノートの並びはコンマ区切り (`1,id:17`)、ほかはそのまま。
 */
export function argument(value: unknown): string {
  if (Array.isArray(value)) return value.map((own) => argument(own)).join(",");
  if (typeof value === "object" && value !== null) {
    if ("type" in value) {
      if ("clip" in value) return argument(value.clip);
      return "scene" in value ? argument(value.scene) : String(value.type);
    }
    if ("macro" in value && "rack" in value) return `${argument(value.rack)}.${argument(value.macro)}`;
    if ("pad" in value) return `pad:${argument(value.pad)}`;
    if ("id" in value) return `id:${String(value.id)}`;
    if ("clip" in value) return `clip:${String(value.clip)}`;
    if ("bar" in value && "beat" in value && "tick" in value) {
      return `${String(value.bar)}:${String(value.beat)}:${String(value.tick)}`;
    }
  }
  return String(value);
}

/** 掴んでいるか (`touch` の `grip`)。 */
const gripWords = (grip: HandGrip): string => (grip.type === "released" ? `released:${grip.at}` : grip.type);

/** `touch` の引数: 掴んでいるか、動かす Command、途中の動き。 */
export const touchWords = ({ grip, commands, moves }: Extract<Request, { op: "touch" }>): string[] => [
  gripWords(grip),
  JSON.stringify(commands),
  JSON.stringify(moves),
];
