import type { AudioChange } from "../types";

/** シェルが 1 語として読む形にする。 */
export const quote = (word: string) => (/^[\w.+\-/:]+$/u.test(word) ? word : `'${word.replaceAll("'", "'\\''")}'`);

/** `audio-set` のオプション。変える項目だけを書く (`--device default --sample-rate 96000 --buffer 256 --channels 3/4`)。 */
export function audioWords({ device, sample_rate: rate, buffer, pair }: AudioChange): string[] {
  return [
    ...(device === undefined ? [] : ["--device", quote(device === "default" ? device : device.id)]),
    ...(rate === undefined ? [] : ["--sample-rate", rate === "default" ? rate : String(rate.hz)]),
    ...(buffer === undefined ? [] : ["--buffer", buffer === "default" ? buffer : String(buffer.frames)]),
    ...(pair === undefined ? [] : ["--channels", pair]),
  ];
}
