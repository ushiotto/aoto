// 演奏を曲に録る: ボタンと進み、曲の画面で延びる帯、終わったあとの帯、文書を離れるとき。
import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { drawingOf } from "../logic/songBlocks";
import { answering, askToClose, renderApp, requests, seen, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { live, performingBecomes, recorded, rolling, STAGE, tellPerformed } from "./performingHarness";
import { recordingBecomes } from "./recordingHarness";
import { openEmptySlot, recording, studio } from "./recordingScene";

vi.mock(import("../api"));
vi.mock(import("../logic/songBlocks"), { spy: true });
afterEach(() => {
  vi.useRealTimers();
});

const DOC = { expected_document: view().document };
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const spans = () =>
  [...document.querySelectorAll<HTMLElement>(".performed-span")].map(
    ({ textContent, className, style }) =>
      `${textContent}${className.includes("rest") ? "/" : ""} ${style.left} ${style.width}`,
  );

/** 録りはじめて、曲の画面を開いたところ。 */
async function performing(change = rolling()) {
  serve(view({ project: STAGE, ...change, song_recording: live() }));
  const user = await renderApp();
  await user.click(button("Song"));
  return user;
}

test("pressing starts, pressing again before the song moves ends the wait, and the focus stays on the button", async () => {
  serve(view({ project: STAGE }));
  const user = await renderApp();
  answering({ song_recording: { turn: 1, clips: 0, knobs: 0 } });
  await user.click(button("曲に録る"));
  expect(await screen.findByText("再生すると録りはじめます")).toBeDefined();
  expect(button("曲に録る").getAttribute("aria-pressed")).toBe("true");
  expect(document.activeElement).toBe(button("曲に録る"));
  // 待っているあいだは、捨てるものがない。
  expect(screen.queryByRole("button", { name: "捨てる" })).toBeNull();
  await user.keyboard("{Enter}");
  expect(requests()).toEqual([
    { op: "song_record_start", ...DOC },
    { op: "song_record_stop", turn: 1, ...DOC },
  ]);
});

test("while recording it says where it began and how many clips, and can throw the performance away", async () => {
  const user = await performing();
  tellPerformed(1, [{ track: 10, spans: [{ start: 0, end: 4, clip: 1 }], now: { start: 4, clip: 2 } }]);
  expect(screen.getByText("小節 1 から · 2 個")).toBeDefined();
  await user.click(button("捨てる"));
  expect(requests()).toEqual([{ op: "song_record_cancel", turn: 1, ...DOC }]);
  // 帯ごと消えても、フォーカスは画面に残る。
  performingBecomes(null);
  expect(screen.queryByRole("region", { name: "演奏の録音" })).toBeNull();
  await waitFor(() => {
    expect(document.activeElement).not.toBe(document.body);
  });
});

test("the input and a performance are not recorded at once, and both buttons say why", async () => {
  serve(view({ project: studio() }));
  await renderApp();
  await openEmptySlot();
  recordingBecomes({ recording: recording() });
  expect(button("曲に録る").getAttribute("aria-disabled")).toBe("true");
  expect(button("曲に録る").title).toContain("先に録音を終えて");
  recordingBecomes({});
  performingBecomes(live());
  expect(button("録音").disabled).toBe(true);
  expect(button("録音").title).toContain("演奏を曲に録っているあいだ");
});

test("the song shows what will be laid: clips named, stopped stretches hatched, and what goes on up to the playhead", async () => {
  await performing(rolling(12));
  tellPerformed(1, [
    { track: 10, spans: [{ start: 0, end: 8, clip: 1 }], now: { start: 8, clip: 2 } },
    { track: 11, spans: [], now: { start: 4, clip: null } },
  ]);
  const [first, growing, rest] = spans();
  expect(first).toBe("Riff 0px 200px");
  expect(growing).toMatch(/^Fill 200px 1\d\d/u);
  expect(rest).toMatch(/^\/ 100px 2\d\d/u);
});

/** 伸びている枠の幅 (px)。 */
const growing = () => {
  const own = document.querySelector<HTMLElement>(".growing");
  if (!own) throw new Error("伸びている枠がありません");
  return Number(own.style.width.replace("px", ""));
};

test("only what grows is drawn again while the song moves; the placements are not", async () => {
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame", "performance"] });
  await performing();
  tellPerformed(1, [{ track: 10, spans: [], now: { start: 0, clip: 1 } }]);
  await settled();
  vi.mocked(drawingOf).mockClear();
  const widths = Array.from({ length: 10 }, () => {
    act(() => {
      vi.advanceTimersByTime(200);
    });
    return growing();
  });
  expect(new Set(widths).size).toBe(10);
  expect(widths).toEqual(widths.toSorted((a, b) => a - b));
  expect(drawingOf).not.toHaveBeenCalled();
});

test("a window that opens asks for the whole; a missed change asks again, and the whole mends the picture", async () => {
  await performing();
  expect(api.wantPerformance).toHaveBeenCalledOnce();
  tellPerformed(1, [{ track: 10, spans: [{ start: 0, end: 4, clip: 1 }] }]);
  tellPerformed(3, [{ track: 11, spans: [{ start: 0, end: 4, clip: 2 }] }]);
  expect(api.wantPerformance).toHaveBeenCalledTimes(2);
  expect(spans()).toEqual(["Riff 0px 100px"]);
  tellPerformed(4, [{ track: 10, spans: [{ start: 0, end: 8, clip: 1 }] }], { whole: true });
  expect(spans()).toEqual(["Riff 0px 200px"]);
});

test("nothing stays behind after the end, however it ended, and a late change does not bring it back", async () => {
  await performing();
  const tracks = [{ track: 10, spans: [{ start: 0, end: 4, clip: 1 }] }];
  tellPerformed(1, tracks);
  expect(spans()).toHaveLength(1);
  performingBecomes(null, { song_recorded: recorded() });
  expect(spans()).toEqual([]);
  tellPerformed(2, tracks);
  expect(spans()).toEqual([]);
  // 次の演奏は、待っているあいだも、前のものを出さない。
  performingBecomes({ turn: 2, clips: 0, knobs: 0 });
  performingBecomes(live({ turn: 2 }));
  expect(spans()).toEqual([]);
});

const bar = () => screen.queryByRole("region", { name: "演奏の結果" });
const undo = () => screen.queryByRole("button", { name: "取り消す" });

test("the result offers undo only for this performance, listening to the song, and putting it away", async () => {
  const user = await performing();
  const away = { ...view().playhead, sources: [{ track: 10, source: "session" as const, next: null, target: null }] };
  performingBecomes(null, { revision: 1, dirty: true, song_recorded: recorded(), playhead: away });
  expect(bar()?.textContent).toContain("演奏を曲に並べました (3 個)");
  await user.click(button("曲を聞く"));
  expect(requests().at(-1)).toMatchObject({ command: { type: "arrange_return", track: null, now: false } });
  await user.click(button("取り消す"));
  expect(requests().at(-1)).toMatchObject({ command: { type: "undo" } });
  expect(bar()).toBeNull();
  // 並べたあとで何か編集していたら、Undo で戻るのは、その編集。
  performingBecomes(null, { revision: 9, song_recorded: recorded({ turn: 2, revision: 8 }) });
  expect(bar()).not.toBeNull();
  expect(undo()).toBeNull();
  await user.click(button("演奏の結果を片づける"));
  expect(bar()).toBeNull();
});

/** 終えると並んで、保存していない変更になる (か、`problem` で並べられない)。 */
const laying = (problem?: string) => {
  answering((request, current) => {
    if (request.op !== "song_record_stop") return {};
    const { revision } = current;
    app(current);
    return problem === undefined
      ? { revision: revision + 1, dirty: true, song_recorded: recorded({ revision: revision + 1 }) }
      : { song_recorded: recorded({ changed: false, placed: 0, problem }) };
  });
};
const app = (current: { song_recording?: unknown }) => {
  delete current.song_recording;
};

test("closing lays the performance first and then asks about the document with it", async () => {
  await performing();
  laying();
  askToClose();
  const asked = await screen.findByRole("alertdialog", { name: "保存していない変更があります" });
  expect(requests()).toEqual([{ op: "song_record_stop", turn: 1, ...DOC }]);
  within(asked).getByRole("button", { name: "保存しない" }).click();
  await waitFor(() => {
    expect(requests().at(-1)).toEqual({ op: "quit", discard: true, ...seen(1) });
  });
});

test("closing with a performance that could not be laid says so instead of quitting", async () => {
  await performing();
  laying("the song is full");
  askToClose();
  const asked = await screen.findByRole("alertdialog", { name: "録ったものが、文書に入っていません" });
  expect(asked.textContent).toContain("the song is full");
  expect(requests()).toHaveLength(1);
  within(asked).getByRole("button", { name: "それでも閉じる" }).click();
  await waitFor(() => {
    expect(requests().at(-1)).toMatchObject({ op: "quit", discard: true });
  });
});

test("New lays the performance first, and declining the question keeps it", async () => {
  const user = await performing();
  laying();
  vi.mocked(api.confirmDiscard).mockResolvedValue(false);
  await user.keyboard("{Meta>}n{/Meta}");
  await waitFor(() => {
    expect(api.confirmDiscard).toHaveBeenCalledExactlyOnceWith(null);
  });
  expect(requests()).toEqual([{ op: "song_record_stop", turn: 1, ...DOC }]);
  expect(screen.getByRole("region", { name: "演奏の結果" })).toBeDefined();
});
