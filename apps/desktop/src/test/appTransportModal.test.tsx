// ダイアログ (保存の競合、前の起動の作業、終了の確認) が出ているあいだ、Space もトランスポートの帯も効かない。
// 本物のブラウザでも押せないことは、visual/tour.spec.ts が確かめる (jsdom は inert の中のクリックを止めない)。
import { fireEvent, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, askToClose, renderApp, requests, sent, serve } from "./appHarness";
import type { Refusal } from "../types";
import { recoverable, view } from "./fixtures";

vi.mock(import("../api"));

const SONG = "/Users/me/song.aoto";
const CHANGED: Refusal = {
  kind: "conflict",
  message: "the file changed",
  found: { bytes: 12, sha256: "ab".repeat(32) },
};
const CONFLICT = "ファイルが、ほかで書き換えられています";
const RECOVERY = "前の起動の、保存していない作業があります";
const CLOSING = "保存していない変更があります";

/** ダイアログの名前と、それが出るまで。 */
const DIALOGS = {
  [CONFLICT]: async () => {
    serve(view({ path: SONG, dirty: true }));
    answering((request) => (request.op === "save" ? CHANGED : {}));
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "Save" }));
    return user;
  },
  [RECOVERY]: () => {
    serve(view({ recovery: [recoverable({ journal: "00000000000000b1.0", path: SONG })], recovery_bytes: 1 }));
    return renderApp();
  },
  [CLOSING]: async () => {
    serve(view({ path: SONG, dirty: true }));
    const user = await renderApp();
    askToClose();
    return user;
  },
};

test.each(Object.entries(DIALOGS))("neither Space nor the transport bar acts behind: %s", async (name, show) => {
  const user = await show();
  const dialog = await screen.findByRole("alertdialog", { name });
  vi.mocked(api.execute).mockClear();

  const bar = screen.getByRole("region", { name: "トランスポート", hidden: true });
  expect(within(bar).getAllByRole("button", { hidden: true }).length).toBeGreaterThan(4);
  expect(bar.closest("[inert]")).not.toBeNull();
  expect(dialog.closest("[inert]")).toBeNull();
  // フォーカスがダイアログの箱にあっても、どこにもなくても、Space は再生にならない (ボタンの上では、そのボタンを押す)。
  for (const target of [dialog, document.body]) fireEvent.keyDown(target, { key: " ", code: "Space" });
  expect(requests()).toEqual([]);

  // 閉じると、効く。
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(bar.closest("[inert]")).toBeNull();
  fireEvent.keyDown(document.body, { key: " ", code: "Space" });
  expect(sent()).toEqual({ type: "transport_toggle" });
});
