// 広い窓に、音を探す欄とトラックの欄を並べるテストの土台。
import { act, fireEvent, screen } from "@testing-library/react";
import { lowWindow } from "./lowWindow";
import { renderApp, requests } from "./appHarness";
import { down, settled } from "./chainHarness";
import { project, track } from "./fixtures";
import { soundRowOf } from "./foundCarry";
import { openHearing } from "./hearScene";
import { over, release } from "./moveHarness";
import { drumTrack, padOn } from "./padFixture";
import { samplerDevice } from "./samplerFixture";

export const KIT = track({ id: 10, name: "Kit", devices: [samplerDevice(null)] });
export const WAVES = track({ id: 11, name: "Waves", devices: [samplerDevice(null, { instrument: "wavetable" })] });
const DRUMS = { ...drumTrack([padOn(1, 36, null, { name: "Kick" })]), id: 13 };
export const WIDE_SONG = project({ tracks: [KIT, WAVES, DRUMS] });

export const button = (name: string) => screen.getByRole("button", { name });
export const press = async (name: string) => {
  fireEvent.click(button(name));
  await settled();
};
/** 右に出ている欄。左から。 */
export const panes = () =>
  Array.from(document.querySelectorAll(".desk > section"), (section) => section.getAttribute("aria-label"));
/** 欄が並ぶ、いちばん狭い窓にする・それより 1 px 狭くする。 */
export const widen = (wide: boolean) => {
  act(() => {
    lowWindow.widen(wide ? "wide" : "narrow");
  });
};

/** 広い窓に、2 つの欄を並べたところ。トラックの欄では、音源のつまみを開く。 */
export async function openBoth(name = "Kit") {
  widen(true);
  await renderApp();
  await press(`${name} のデバイスチェーン`);
  await press(`${name} 1 Source`);
  await openHearing();
}

/** トラックの欄の中の、`selector` の要素。 */
export const inChain = (selector: string) =>
  screen.getByRole("region", { name: "デバイスチェーン" }).querySelector(selector);
export const source = () => inChain(".source-place");
export const imports = () => requests().flatMap((request) => (request.op === "asset_import" ? [request.into] : []));

/** 一覧の Snare を、`under` の上まで運んだところ。戻り値は、そこで離す。 */
export function carryOver(under: Element | null): () => void {
  const row = soundRowOf(/Snare/u);
  down(row, 10, 10);
  over(row, under);
  return () => {
    release(row);
  };
}
