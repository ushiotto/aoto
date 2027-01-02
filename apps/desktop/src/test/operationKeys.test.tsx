// 人がキーを付けると画面のボタンを押す操作のすべて: キーは、ボタンを押したのと同じことをし、見えないボタンは押さない。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, requests, tellJob } from "./appHarness";
import { tick } from "./closeHarness";
import { after, lookOn, PRESSED, showWith, WHERE } from "./keyedButtons";
import { answerDialogs } from "./operationPresses";
import { SCREENS } from "./operationScreens";
import { dialog, press } from "./screenSteps";

vi.mock(import("../api"));
answerDialogs();

test.each(Object.keys(SCREENS))("%s can be searched for the buttons", async (name) => {
  await lookOn(name);
  expect(document.querySelector("button[data-operation]")).not.toBeNull();
});

test("every such button is on some screen, once in the place its key works in", () => {
  expect(
    PRESSED.map(({ id }) => id).filter((id) => !WHERE.has(id)),
    "ボタンがどの確かめる画面にもありません。src/test/operationScreens.ts に、ボタンの出る画面を足してください。",
  ).toEqual([]);
});

test.each(PRESSED.map((operation) => ({ id: operation.id, operation })))(
  "$id does with a key what a click does, in the place its row names",
  async ({ operation }) => {
    const clicked = await after(operation, "click");
    expect(clicked.worksThere).toBe(true);
    expect(await after(operation, "key")).toEqual(clicked);
  },
);

const pressKey = async () => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "F9" });
  await act(tick);
};
const jobButtons = () => document.querySelectorAll("button[data-operation=job_cancel]");
const PLAIN = "the session, the piano roll and the audio settings";

test("no key presses a button behind an open dialog", async () => {
  for (const id of ["song_record_start", "sounds_open", "track_add"]) {
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ、画面を作り直す
    await showWith(PLAIN, id);
    fireEvent.keyDown(document.body, { key: "/", metaKey: true });
    // oxlint-disable-next-line no-await-in-loop -- 同上
    await dialog("ショートカット");
    const [before, text] = [requests().length, document.body.textContent];
    // oxlint-disable-next-line no-await-in-loop -- 同上
    await pressKey();
    expect(requests().slice(before), id).toEqual([]);
    expect(document.body.textContent, id).toBe(text);
  }
});

test("no key presses a button of a pane that is closed", async () => {
  await showWith(PLAIN, "bounce_open");
  expect(document.querySelector("[data-operation=chain_close]")).toBeNull();
  const text = document.body.textContent;
  await pressKey();
  expect(document.body.textContent).toBe(text);
});

test("no key chooses between two buttons of one operation: a running job and a long save can both be given up", async () => {
  await showWith(PLAIN, "job_cancel");
  const job = { id: "00000000000000b1.3", kind: "import", state: "running", done_bytes: 1, total_bytes: 4 } as const;
  tellJob(job);
  expect(jobButtons()).toHaveLength(1);
  act(() => {
    external({ job, saving: { job: "00000000000000b1.4", path: "/Volumes/Slow/song.aoto" } }, { op: "show" });
  });
  expect(jobButtons()).toHaveLength(2);
  const before = requests().length;
  await pressKey();
  expect(requests().slice(before)).toEqual([]);
});

test("a key leaves the focus where it is", async () => {
  await showWith(PLAIN, "metronome_toggle");
  await press("音声の設定");
  const other = screen.getAllByRole("button", { name: "Bass シーン1 Riff" })[0];
  act(() => {
    other?.focus();
  });
  await pressKey();
  expect(document.activeElement).toBe(other);
});
