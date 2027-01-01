// 途中で拍子やテンポの変わる曲と、その旗と欄。
import { fireEvent, screen } from "@testing-library/react";
import { external } from "./appHarness";
import { settled } from "./chainHarness";
import { project, track } from "./fixtures";
import { press } from "./screenSteps";
import type { SignatureChange } from "../types";

export { press } from "./screenSteps";

export const change = (at: number, numerator: number, denominator = 4): SignatureChange => ({
  at,
  signature: { numerator, denominator },
});
/** 8 小節め (28 拍) までが見える曲。 */
export const changingSong = (...signatures: SignatureChange[]) => project({ tracks: [track()], signatures });
export const flag = (name: RegExp | string = /^小節 \d+ から/u) => screen.getByRole("button", { name });
/** 曲の画面で、旗をキーで開く。 */
export const openFlag = async (name?: RegExp | string) => {
  await press("Song");
  fireEvent.click(flag(name));
  await settled();
};
/** 拍子の変わる曲の、欄を開いた画面。 */
export const showChanging = async () => {
  external({ project: changingSong(change(8, 3)) }, { op: "show" });
  await settled();
  await openFlag();
};

/** 8 小節 (32 拍) が見える、頭が 120 BPM の曲。組は、拍と BPM。 */
export const paced = (...tempos: [at: number, bpm: number][]) =>
  project({ tempo: 120, tracks: [track()], tempos: tempos.map(([at, bpm]) => ({ at, bpm })) });
export const tempoFlag = (name: RegExp | string = /BPM$/u) => screen.getByRole("button", { name });
/** 曲の画面で、旗をキーで開く。 */
export const openTempo = async (name?: RegExp | string) => {
  await press("Song");
  fireEvent.click(tempoFlag(name));
  await settled();
};
/** テンポの変わる曲の、欄を開いた画面。 */
export const showPaced = async () => {
  external({ project: paced([8, 90]) }, { op: "show" });
  await settled();
  await openTempo();
};
