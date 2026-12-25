// ダイアログのボタンは、ダブルクリックの 2 打目 (detail が 2 以上のクリック) では押せない。段が替わると、2 打目は、
// 1 打目のときには無かったボタンに当たる。src/components/Dialog.tsx が 1 か所で止めるので、どのダイアログでも同じ。
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { Dialog } from "../components/Dialog";
import type { Refusal, Request, View } from "../types";
import { answering, askToClose, renderApp, requests, serve } from "./appHarness";
import { tick } from "./closeHarness";
import { recoverable, view } from "./fixtures";

vi.mock(import("../api"));

const SONG = "/Users/me/song.aoto";
const DIRTY = view({ path: SONG, dirty: true, revision: 4, recovery: [recoverable()], recovery_bytes: 100 });
const CONFLICT: Refusal = { kind: "conflict", message: "changed", found: { bytes: 12, sha256: "ab".repeat(32) } };
const press = async (name: string, detail = 1) => {
  fireEvent.click(await screen.findByRole("button", { name }), { detail });
  await tick();
};
const refusing = (request: Request): Partial<View> | Refusal =>
  request.op === "save" || (request.op === "recover" && request.force !== true) ? CONFLICT : {};

beforeEach(() => {
  serve(DIRTY);
  answering(refusing);
});

test("a dialog takes a single click or a key, never the rest of a double click, inside its children too", () => {
  const choose = vi.fn<(choice: "yes") => void>();
  const inner = vi.fn<() => void>();
  render(
    <Dialog
      title="t"
      buttons={[{ choice: "yes", operation: "cancel", label: "はい", primary: true }]}
      escape={null}
      onChoose={choose}
    >
      <a href="#x" onClick={inner}>
        中
      </a>
    </Dialog>,
  );
  for (const target of [screen.getByRole("button"), screen.getByRole("link")])
    for (const detail of [2, 3]) fireEvent.click(target, { detail });
  expect([choose.mock.calls, inner.mock.calls]).toEqual([[], []]);
  // キーで押したクリックの detail は 0。
  for (const detail of [0, 1]) fireEvent.click(screen.getByRole("button"), { detail });
  expect(choose).toHaveBeenCalledTimes(2);
});

const LATER = "あとで";
const RECOVER = "song.aoto の作業を取り戻す";
/** 失うもののあるボタンと、それが出るまでに押すもの。 */
const DESTRUCTIVE: [string, string[], string][] = [
  ["overwriting", [LATER, "Save"], "この版を置き換える"],
  ["reopening while dirty", [LATER, "Save", "ディスクの版を開き直す"], "編集を捨てて開き直す"],
  ["discarding work", ["song.aoto の作業を捨てる"], "捨てる"],
  ["recovering over unsaved edits", [RECOVER], "いまの編集を捨てて取り戻す"],
  ["forcing", [RECOVER, "いまの編集を捨てて取り戻す", "ファイルが違っても取り戻す…"], "それでも取り戻す"],
];

test.each(DESTRUCTIVE)("%s is not done by the second half of a double click", async (_, before, name) => {
  await renderApp();
  // oxlint-disable-next-line no-await-in-loop -- 前の段が出てから、次のボタンを押す
  for (const each of before) await press(each);
  const sent = requests().length;
  await press(name, 2);
  expect(requests()).toHaveLength(sent);
  await press(name);
  expect(requests()).toHaveLength(sent + 1);
});

test("closing without saving is not done by the second half of a double click", async () => {
  await renderApp();
  askToClose();
  await press("保存しない", 2);
  expect(requests()).toEqual([]);
  await press("保存しない");
  expect(requests()).toMatchObject([{ op: "quit", discard: true }]);
});
