// 音から表を切る欄を開いた画面と、切る依頼に答えるアプリ役。
import { screen, waitFor, within } from "@testing-library/react";
import { expect } from "vitest";
import type { TableCutOrder, TableCutReport } from "../types";
import { answering, renderApp, requests } from "./appHarness";
import type { Answer } from "./appRole";
import { project, track } from "./fixtures";
import { asset, samplerDevice } from "./samplerFixture";

export const PREFIX = "Bass 1 Source";
export const GROWL = asset(40, "growl.wav", "aa", { frames: 1000, channels: 1 });
export const SONG = project({
  tracks: [track({ devices: [samplerDevice(null, { instrument: "wavetable", wt_table: "own", table: null })] })],
  assets: [GROWL, asset(41, "hiss.wav", "bb", { frames: 600 })],
});

const wave = { start: 0, frames: 100, unpitched: false, closed: true };
export const REPORT: TableCutReport = {
  name: "growl.wav",
  sample_rate: 48_000,
  mixed: false,
  frames: 1000,
  start: 0,
  end: 1000,
  cycle: { type: "pitch" },
  fade: 0.125,
  waves: [wave, { ...wave, start: 500, unpitched: true }],
  outline: [
    [-900, 900],
    [-100, 100],
  ],
};
export const ORDER: TableCutOrder = {
  source: { type: "asset", asset: { id: 40 } },
  track: { id: 10 },
  cycle: { type: "pitch" },
  waves: 64,
  fade: 0.125,
};

export const cuts = () => requests().filter((request) => request.op === "table_cut");
/** 尋ねたもの (`dry_run`) だけ。 */
export const asked = () => cuts().flatMap(({ order }) => (order.dry_run === true ? [order] : []));
export const face = () => within(screen.getByRole("region", { name: `${PREFIX} の表` }));
export const button = () => face().getByRole("button", { name: "切って鳴らす" });
export const said = () => button().getAttribute("title");
export const figure = () => face().getByRole("figure", { name: `${PREFIX} の切る音 growl.wav の波形` });

export async function openCutter() {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  await user.click(face().getByRole("button", { name: "音から切る…" }));
  return user;
}
/** 尋ねれば、すぐに答えるアプリ。 */
/** `table_cut` にだけ `answer` を返す。 */
export const cutting = (answer: () => Answer) => {
  answering((request) => (request.op === "table_cut" ? answer() : {}));
};
export const ready = () => {
  cutting(() => ({ table_cut: REPORT }));
};
export async function openGrowl() {
  ready();
  const user = await openCutter();
  await user.click(face().getByRole("button", { name: /growl\.wav/u }));
  await waitFor(() => {
    expect(button()).toHaveProperty("disabled", false);
  });
  return user;
}
