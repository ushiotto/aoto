// 画面のどのボタンも、キーの登録簿 (src/logic/keymap.ts) の操作を名乗り、押すと、その操作が書いているとおりのものだけを送ること。
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { OpButton } from "../components/OpButton";
import { OPERATIONS } from "../logic/keymap";
import type { Operation } from "../logic/keyPress";
import { answering, askToClose, external, renderApp, requests, serve } from "./appHarness";
import type { Refusal } from "../types";
import { tick } from "./closeHarness";
import { clip, note, project, recoverable, track, view } from "./fixtures";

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
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/copy.aoto");
});

const CONFLICT: Refusal = { kind: "conflict", message: "changed", found: { bytes: 12, sha256: "ab".repeat(32) } };

/** 前の起動が残した作業の一覧を出す (この文書には、保存していない編集もある)。 */
async function leftBehind() {
  // 届いた表示が手順に伝わる (描いたあとの effect) まで待ってから、しるしを押す。
  act(() => {
    external({ recovery: [recoverable()], recovery_bytes: 100 }, { op: "show" });
  });
  fireEvent.click(await screen.findByRole("button", { name: "未保存の作業 1 件" }));
  await screen.findByRole("list", { name: "保存していない作業" });
}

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
  "a save conflict": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await screen.findByRole("alertdialog", { name: "ファイルが、ほかで書き換えられています" });
  },
  "the question before reopening": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    fireEvent.click(await screen.findByRole("button", { name: "ディスクの版を開き直す" }));
    await screen.findByRole("button", { name: "編集を捨てて開き直す" });
  },
  "a conflict that was refused again": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    fireEvent.click(await screen.findByRole("button", { name: "この版を置き換える" }));
    await screen.findByRole("button", { name: "この版を置き換える…" });
  },
  "the question before replacing a newer version": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    fireEvent.click(await screen.findByRole("button", { name: "この版を置き換える" }));
    fireEvent.click(await screen.findByRole("button", { name: "この版を置き換える…" }));
    await screen.findByRole("button", { name: "新しい版を置き換える" });
  },
  "work left by the previous run": async () => {
    await leftBehind();
  },
  "the question before discarding that work": async () => {
    await leftBehind();
    fireEvent.click(screen.getByRole("button", { name: "song.aoto の作業を捨てる" }));
    await screen.findByRole("button", { name: "捨てる" });
  },
  "the question before recovering over unsaved edits": async () => {
    await leftBehind();
    fireEvent.click(screen.getByRole("button", { name: "song.aoto の作業を取り戻す" }));
    await screen.findByRole("button", { name: "いまの編集を捨てて取り戻す" });
  },
  "the question before recovering onto a file that does not match": async () => {
    await leftBehind();
    answering((request) => (request.op === "recover" && request.force !== true ? CONFLICT : {}));
    fireEvent.click(screen.getByRole("button", { name: "song.aoto の作業を取り戻す" }));
    fireEvent.click(await screen.findByRole("button", { name: "いまの編集を捨てて取り戻す" }));
    await screen.findByRole("button", { name: "ファイルが違っても取り戻す…" });
  },
  "the question before giving up unsaved edits for that file": async () => {
    await leftBehind();
    answering((request) => (request.op === "recover" && request.force !== true ? CONFLICT : {}));
    fireEvent.click(screen.getByRole("button", { name: "song.aoto の作業を取り戻す" }));
    fireEvent.click(await screen.findByRole("button", { name: "いまの編集を捨てて取り戻す" }));
    fireEvent.click(await screen.findByRole("button", { name: "ファイルが違っても取り戻す…" }));
    await screen.findByRole("button", { name: "それでも取り戻す" });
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
  OPERATIONS.find(
    (operation) => operation.id === (element instanceof HTMLElement ? element.dataset["operation"] : undefined),
  );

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

const nameOf = (element: Element) => element.getAttribute("aria-label") ?? element.textContent;

/** 画面 `name` の `index` 番めのボタンを押して、操作に書いていないのに送られたもの。 */
async function pressed(name: string, index: number): Promise<string[]> {
  cleanup();
  await show(name);
  const element = buttons()[index];
  if (element === undefined) throw new Error(`${name}: ボタン ${index} がありません`);
  const before = requests().length;
  const may = allowed(operationOf(element));
  fireEvent.click(element);
  // 選んでもらう (保存先など) のあとに続く依頼まで、出そろうのを待つ。
  await act(tick);
  return requests()
    .slice(before)
    .map((request) => (request.op === "dispatch" ? request.command.type : request.op))
    .filter((sent) => !may.includes(sent))
    .map((sent) => `${nameOf(element)}: ${sent}`);
}

test.each(Object.keys(SCREENS))("every button on %s names a registered operation", async (name) => {
  await show(name);
  const strangers = buttons().filter((element) => operationOf(element) === undefined);
  expect(
    strangers.map((element) => nameOf(element)),
    "ボタンは src/components/OpButton.tsx で描き、`operation` に src/logic/keymap.ts の操作の id を書いてください。",
  ).toEqual([]);
});

test.each(Object.keys(SCREENS))("pressing any button on %s sends only what its operation says", async (name) => {
  await show(name);
  const wrong: string[] = [];
  for (const index of buttons().keys()) {
    // oxlint-disable-next-line no-await-in-loop -- 1 つ押すたびに、同じ画面を作り直す
    wrong.push(...(await pressed(name, index)));
  }
  expect(wrong, "ボタンの `operation` が、押したときに送るものと違います。").toEqual([]);
});

test("a button cannot name an operation that is not in the table", () => {
  // @ts-expect-error -- 登録簿に無い名前は、型が通らない
  render(<OpButton operation="both_panels">Both</OpButton>);
  expect(operationOf(screen.getByRole("button"))).toBeUndefined();
});
