// フォーカスのあった部品が消えても (欄が閉じた、CLI が消した)、フォーカスは画面のどこかの区画に残り、次の Enter や Delete は、選んでいないものに当たらない。
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { external, renderApp, requests, serve } from "./appHarness";
import { CHAIN, openChain, panel, settled } from "./chainHarness";
import { clip, note, project, track, view } from "./fixtures";
import { SCREENS, STATE } from "./operationScreens";
import { nameOf } from "./screenSteps";
import { summariesOf } from "./summary";

vi.mock(import("../api"));

beforeEach(() => {
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
});

const FOCUSABLE = "button:not(:disabled), select:not(:disabled), input:not(:disabled), [tabindex]";
/** 同じ種類の部品は、1 つで代表する: 何の中の、何をする、どの部品か。 */
const kindOf = (element: HTMLElement) =>
  [
    element.closest("section, header, main, [role=alertdialog]")?.className,
    element.tagName,
    element.dataset["operation"] ?? element.className,
  ].join(" ");
/** フォーカスを受け取れるものの、種類ごとに 1 つめの番号。 */
function representatives(): number[] {
  const found = new Map<string, number>();
  for (const [index, element] of focusable().entries())
    if (!found.has(kindOf(element))) found.set(kindOf(element), index);
  return Array.from(found.values());
}
const focusable = () =>
  Array.from(document.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (element) => element.closest("[inert]") === null,
  );

async function show(name: string) {
  cleanup();
  serve(STATE);
  await renderApp();
  await SCREENS[name]?.();
  await settled();
}

/** 画面 `name` の `index` 番めの部品にフォーカスがあるときに、CLI が中身を空にして、Enter を押したあとの、困ったこと。 */
async function emptied(name: string, index: number): Promise<string[]> {
  await show(name);
  const element = focusable()[index];
  if (element === undefined) throw new Error(`${name}: 部品 ${index} がありません`);
  act(() => {
    element.focus();
  });
  const before = requests().length;
  act(() => {
    external({ project: project({ tracks: [], mappings: [], assets: [] }), revision: 9, samples: [] }, { op: "show" });
  });
  await settled();
  if (element.isConnected && !element.matches(":disabled")) return [];
  const now = document.activeElement;
  if (now === null || now === document.body || !now.isConnected) return [`${nameOf(element)}: フォーカスが無くなった`];
  fireEvent.keyDown(now, { key: "Enter" });
  await settled();
  const wrong = now.matches("button, [role=slider]") && now.closest("[role=alertdialog]") === null;
  return wrong || requests().length > before ? [`${nameOf(element)}: ${nameOf(now)} が、代わりに押される`] : [];
}

test.for(Object.keys(SCREENS))(
  "on %s, whatever had the focus, an outside change that takes it away leaves the focus on the screen",
  { timeout: 60_000 },
  async (name, { signal }) => {
    await show(name);
    const wrong: string[] = [];
    for (const index of representatives()) {
      signal.throwIfAborted();
      // oxlint-disable-next-line no-await-in-loop -- 1 つ確かめるたびに、同じ画面を作り直す
      wrong.push(...(await emptied(name, index)));
    }
    expect(wrong).toEqual([]);
  },
);

const nameButton = () => screen.getByRole("button", { name: "Bass の名前を変える" });
test("a name that is finished or given up leaves the focus on the name", async () => {
  await show("");
  for (const key of ["Enter", "Escape"]) {
    act(() => {
      nameButton().focus();
    });
    fireEvent.doubleClick(nameButton());
    fireEvent.keyDown(screen.getByRole("textbox", { name: "Bass の新しい名前" }), { key });
    expect(document.activeElement, key).toBe(nameButton());
  }
});

test("a question before removing a track that is answered No gives the focus back to its button", async () => {
  await show("");
  fireEvent.click(screen.getByRole("button", { name: "Bass を消す" }));
  fireEvent.click(screen.getByRole("button", { name: "No" }));
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Bass を消す" }));
});

test("a click on an empty place takes the focus away, and nothing takes it back", async () => {
  await show("");
  const button = screen.getByRole("button", { name: "Bass の名前を変える" });
  act(() => {
    button.focus();
    button.blur();
  });
  await settled();
  act(() => {
    external({ project: project({ tracks: [] }), revision: 9 }, { op: "show" });
  });
  await settled();
  expect(document.activeElement).toBe(document.body);
});

/** 2 本のトラックの 1 本め (Bass) を、CLI が消す。 */
const DRUMS = track({ id: 11, name: "Drums", clips: [clip({ id: 60, name: "Beat" }), null] });
function openTwo() {
  serve(view({ project: project({ tracks: [track({ clips: [clip({ name: "Riff" }), null] }), DRUMS] }) }));
  return renderApp();
}
async function bassIsRemoved() {
  act(() => {
    external({ project: project({ tracks: [DRUMS] }), revision: 1 }, { op: "show" });
  });
  await settled();
}

test("when a neighbour takes the place of what had the focus, the next key does not press the neighbour", async () => {
  await openChain();
  act(() => {
    panel().getByRole("button", { name: "Bass 6 EQ" }).focus();
  });
  const rest = CHAIN.filter(({ kind }) => kind !== "eq");
  act(() => {
    external({ project: project({ tracks: [track({ devices: rest })] }), revision: 1 }, { op: "show" });
  });
  await settled();
  // 同じ場所に来た 6 Saturator ではなく、それを囲む欄に。
  expect(document.activeElement).toBe(screen.getByRole("region", { name: "デバイスチェーン" }));
});

test("a name whose track goes away does not leave the next Backspace to the grid", async () => {
  const user = await openTwo();
  fireEvent.click(screen.getByRole("button", { name: "Drums シーン1 Beat" }));
  await settled();
  fireEvent.doubleClick(nameButton());
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Bass の新しい名前" }));
  const before = requests().length;
  await bassIsRemoved();
  expect(document.activeElement).not.toBe(document.body);
  expect(document.activeElement?.closest("[data-key-area]")).toBeNull();
  await user.keyboard("{Backspace}");
  await settled();
  expect(requests()).toHaveLength(before);
});

const BEAT = "Drums シーン1 Beat";
const beatSong = (notes = [note({ id: 200, pitch: 48, start: 1 })]) =>
  project({ tracks: [track(), { ...DRUMS, clips: summariesOf([clip({ id: 60, name: "Beat", notes }), null]) }] });
/** フォーカスを置く場所と、それが欄ごと無くなる中身。どれも、終わりには Beat がマス目で選ばれている。 */
const PANELS = [
  {
    what: "a device whose track goes away",
    reach: async () => {
      fireEvent.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
      await settled();
      return panel().getByRole("button", { name: "Bass 5 Gain" });
    },
    gone: project({ tracks: beatSong().tracks.slice(1) }),
  },
  {
    what: "a note whose clip goes away and comes back",
    reach: () => Promise.resolve(screen.getByRole("button", { name: /拍目のノート/u })),
    gone: project({ tracks: [track(), { ...DRUMS, clips: [null, null] }] }),
  },
];
test.each(PANELS)("$what does not leave the next Delete to the clip selected in the grid", async ({ reach, gone }) => {
  serve(view({ project: beatSong() }));
  const user = await renderApp();
  fireEvent.click(screen.getByRole("button", { name: BEAT }));
  await settled();
  const element = await reach();
  act(() => {
    element.focus();
  });
  const before = requests().length;
  for (const [index, now] of [gone, beatSong([])].entries()) {
    act(() => {
      external({ project: now, revision: index + 1 }, { op: "show" });
    });
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ、画面に出るのを待つ
    await settled();
    expect(document.activeElement).not.toBe(document.body);
    // oxlint-disable-next-line no-await-in-loop -- 同じ
    await user.keyboard("{Delete}{Backspace}");
  }
  await settled();
  expect(requests().slice(before)).toEqual([]);
  // マス目にフォーカスがあれば、同じキーが Beat を消す (選ばれている)。
  act(() => {
    screen.getByRole("main").focus();
  });
  await user.keyboard("{Delete}");
  await settled();
  expect(requests().slice(before)).toMatchObject([{ command: { type: "clip_clear", scene: { clip: 60 } } }]);
});

test("a region that takes over the focus is outlined only once a key is pressed, and is given back afterwards", async () => {
  const user = await openTwo();
  act(() => {
    screen.getByRole("button", { name: "Bass を消す" }).focus();
  });
  await bassIsRemoved();
  const region = document.activeElement;
  expect(document.querySelector("[data-focus-kept=quiet]")).toBe(region);
  await user.keyboard("{Shift}");
  expect(document.querySelector("[data-focus-kept=shown]")).toBe(region);
  act(() => {
    screen.getByRole("button", { name: "Drums を消す" }).focus();
  });
  expect(document.querySelector("[data-focus-kept]")).toBeNull();
});
