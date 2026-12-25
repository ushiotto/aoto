// 画面のどのボタンも、キーの登録簿 (src/logic/keymap.ts) の操作を名乗り、押すと、その操作が書いているとおりのものだけを送ること。
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { OpButton } from "../components/OpButton";
import { OPERATIONS } from "../logic/keymap";
import type { Operation } from "../logic/keyPress";
import { answering, askToClose, renderApp, requests, serve } from "./appHarness";
import { clip, note, project, track, view } from "./fixtures";

vi.mock(import("../api"));

const STATE = view({
  project: project({
    tracks: [track({ clips: [clip({ name: "Riff", notes: [note({ id: 100, pitch: 48, start: 1 })] }), null] })],
  }),
  path: "/Users/me/song.aoto",
  dirty: true,
  revision: 4,
});

beforeEach(() => {
  serve(STATE);
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/copy.aoto");
});

/** 確かめる画面: 何かを開いた状態を作る。 */
const SCREENS: Record<string, () => Promise<unknown>> = {
  "the session, the piano roll and the audio settings": async () => {
    fireEvent.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
    fireEvent.click(screen.getByRole("button", { name: "音声の設定" }));
    await screen.findByRole("region", { name: "音声の設定" });
  },
  "the question before removing a track": async () => {
    fireEvent.click(screen.getByRole("button", { name: "Bass を消す" }));
    await screen.findByRole("alertdialog");
  },
  "the shortcut list": async () => {
    fireEvent.click(screen.getByRole("button", { name: "ショートカットの一覧" }));
    await screen.findByRole("alertdialog");
  },
  "the question before closing": async () => {
    askToClose();
    await screen.findByRole("alertdialog", { name: "保存していない変更があります" });
  },
  "a close that stopped": async () => {
    answering({ kind: "rejected", message: "disk full" });
    askToClose();
    fireEvent.click(await screen.findByRole("button", { name: "保存" }));
    await screen.findByRole("alertdialog", { name: "閉じていません" });
  },
};

const buttons = () => screen.getAllByRole("button", { hidden: true });
const operationOf = (element: Element): Operation | undefined =>
  OPERATIONS.find((operation) => operation.id === element.getAttribute("data-operation"));

/** その操作が、アプリに送ってよいもの。 */
function allowed(operation: Operation | undefined): readonly string[] {
  if (operation === undefined) return [];
  const { produces } = operation;
  switch (produces.kind) {
    case "actions":
    case "pointer":
      return produces.commands;
    case "request":
      return produces.ops;
    case "file":
      return [{ new: "new", open: "open", save: "save", save_as: "save", close: "quit" }[produces.action]];
    case "ui":
      return [];
    default:
      return produces satisfies never;
  }
}

async function show(name: string) {
  serve(STATE);
  await renderApp();
  await SCREENS[name]?.();
}

test.each(Object.keys(SCREENS))("every button on %s names a registered operation", async (name) => {
  await show(name);
  const strangers = buttons()
    .filter((element) => operationOf(element) === undefined)
    .map((element) => element.getAttribute("aria-label") ?? element.textContent);
  expect(
    strangers,
    "ボタンは src/components/OpButton.tsx で描き、`operation` に src/logic/keymap.ts の操作の id を書いてください。",
  ).toEqual([]);
});

test.each(Object.keys(SCREENS))("pressing any button on %s sends only what its operation says", async (name) => {
  await show(name);
  const count = buttons().length;
  const wrong: string[] = [];
  for (let index = 0; index < count; index += 1) {
    cleanup();
    // oxlint-disable-next-line no-await-in-loop -- 1 つ押すたびに、同じ画面を作り直す
    await show(name);
    const before = requests().length;
    const element = buttons()[index];
    if (element === undefined) throw new Error(`${name}: ボタン ${index} がありません`);
    const operation = operationOf(element);
    fireEvent.click(element);
    // oxlint-disable-next-line no-await-in-loop -- 押したあとの依頼が出そろうのを待つ
    await vi.waitFor(() => Promise.resolve());
    const sent = requests()
      .slice(before)
      .map((request) => (request.op === "dispatch" ? request.command.type : request.op));
    const extra = sent.filter((type) => !allowed(operation).includes(type));
    if (extra.length > 0) wrong.push(`${operation?.id ?? "?"} (${element.textContent}): ${extra.join(", ")}`);
  }
  expect(wrong, "ボタンの `operation` が、押したときに送るものと違います。").toEqual([]);
});

test("a button cannot name an operation that is not in the table", () => {
  // @ts-expect-error -- 登録簿に無い名前は、型が通らない
  render(<OpButton operation="both_panels">Both</OpButton>);
  expect(operationOf(screen.getByRole("button"))).toBeUndefined();
});
