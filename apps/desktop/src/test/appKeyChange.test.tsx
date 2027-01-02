// ショートカットの一覧でキーを替える: 押したキーが付き、すぐ効き、ぶつかれば持ち主を見せ、CLI が替えたものも届く。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { BY_CHARACTER } from "../logic/keyChange";
import { answering, external, holdNextAnswer, renderApp, requests, serve } from "./appHarness";
import { app } from "./appRole";
import { keyReport } from "./keyModel";
import { keysAnswer } from "./keyRole";

vi.mock(import("../api"));

type User = Awaited<ReturnType<typeof renderApp>>;

async function start(report = keyReport()): Promise<User> {
  serve();
  app.keys = report;
  const user = await renderApp();
  answering(keysAnswer);
  await user.keyboard("{Meta>}/{/Meta}");
  return user;
}
const LIST = "ショートカットの一覧を開く (Esc で閉じる)";
const list = () => screen.getByRole("alertdialog", { name: "ショートカット" });
const keyOf = (label: string) =>
  within(list()).getByRole("button", { name: (name) => name.startsWith(`「${label}」のキーを替える`) });
const panel = () => screen.queryByRole("region", { name: "キーを替える" });
const sent = () => requests().filter(({ op }) => op.startsWith("keys"));
const open = async (user: User, label: string) => {
  await user.click(keyOf(label));
  await vi.waitFor(() => {
    expect(document.activeElement).toBe(screen.getByRole("region", { name: "新しいキー" }));
  });
};

test("a pressed key is given to the operation, works at once, and is named on the buttons", async () => {
  const user = await start();
  await open(user, LIST);
  await user.keyboard("{Meta>}b{/Meta}");
  expect(sent()).toEqual([{ op: "keys_set", operation: "shortcuts", keys: ["cmd+b"] }]);
  await vi.waitFor(() => {
    expect(panel()).toBeNull();
  });
  expect(keyOf(LIST).textContent).toBe("⌘B");
  await vi.waitFor(() => {
    expect(document.activeElement).toBe(keyOf(LIST));
  });
  await user.keyboard("{Escape}");
  await user.keyboard("{Meta>}/{/Meta}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await user.keyboard("{Meta>}b{/Meta}");
  expect(list()).toBeDefined();
  expect(screen.getByRole("button", { name: "ショートカットの一覧", hidden: true }).title).toContain("⌘B");
});

test("a key that another operation has shows who has it, and one press takes it", async () => {
  const user = await start();
  await open(user, LIST);
  await user.keyboard("{Meta>}s{/Meta}");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("⌘S は、「保存」が使っています");
  await user.click(within(alert).getByRole("button", { name: "「保存」から外して、ここに付ける" }));
  expect(sent().at(-1)).toEqual({ op: "keys_set", operation: "shortcuts", keys: ["cmd+s"], take: true });
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("キーなし");
  });
  expect(sent()).toHaveLength(2);
});

test("a key of an operation that cannot give it away is refused without a way out", async () => {
  const user = await start();
  await open(user, "保存");
  await user.keyboard("{Meta>}w{/Meta}");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("キーを替えられない操作");
  expect(within(alert).queryByRole("button")).toBeNull();
  expect(panel()).not.toBeNull();
});

test("keys can be added, taken away and put back, and Escape changes nothing", async () => {
  const user = await start();
  await open(user, "保存");
  await user.keyboard("{Escape}");
  expect(panel()).toBeNull();
  expect(list()).toBeDefined();
  expect(sent()).toEqual([]);

  await open(user, "保存");
  await user.click(screen.getByRole("button", { name: "足す" }));
  act(() => {
    screen.getByRole("region", { name: "新しいキー" }).focus();
  });
  await user.keyboard("{F5}");
  expect(sent().at(-1)).toEqual({ op: "keys_set", operation: "save", keys: ["cmd+s", "f5"] });
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("⌘S / F5");
  });

  await open(user, "保存");
  await user.click(screen.getByRole("button", { name: "キーなしにする" }));
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("キーなし");
  });
  await open(user, "保存");
  await user.click(screen.getByRole("button", { name: "既定 (⌘S) に戻す" }));
  expect(sent().at(-1)).toEqual({ op: "keys_reset", operation: "save" });
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("⌘S");
  });
});

test("everything goes back to the defaults only after a question", async () => {
  const user = await start(keyReport({ save: ["f5"], undo: [] }));
  await user.click(screen.getByRole("button", { name: "すべてのキーを既定に戻す…" }));
  expect(sent()).toEqual([]);
  await user.click(screen.getByRole("button", { name: "すべて戻す" }));
  expect(sent()).toEqual([{ op: "keys_reset", operation: null }]);
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("⌘S");
  });
  expect(screen.queryByRole("button", { name: "すべてのキーを既定に戻す…" })).toBeNull();
});

test("held, composed and modifier keys choose nothing, and no key reaches another operation", async () => {
  const user = await start();
  await open(user, "保存");
  const box = screen.getByRole("region", { name: "新しいキー" });
  fireEvent.keyDown(box, { key: "Meta", metaKey: true });
  fireEvent.keyDown(box, { key: "x", repeat: true });
  fireEvent.keyDown(box, { key: "k", isComposing: true });
  expect(requests()).toEqual([]);
  // ブラウザの動き (Space のスクロールなど) も起こさない。
  expect(fireEvent.keyDown(box, { key: " " })).toBe(false);
  expect(requests().map(({ op }) => op)).toEqual(["keys_set"]);
});

test("the list says, before anything is changed, that a key goes by its character", async () => {
  await start();
  expect(list().textContent).toContain(BY_CHARACTER);
});

test("an operation with a fixed key offers no change", async () => {
  await start();
  expect(within(list()).queryByRole("button", { name: /^「プロジェクトを閉じる/u })).toBeNull();
  expect(within(list()).queryAllByRole("button", { name: /のキーを替える/u })).toHaveLength(222);
});

test("a change from the command line reaches the open window", async () => {
  await start();
  app.keys = keyReport({ save: ["f5"] });
  act(() => {
    external({}, { op: "keys_set", operation: "save", keys: ["f5"] });
  });
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("F5");
  });
});

test("the keys of the last time work from the start, before the list was ever opened", async () => {
  serve();
  app.keys = keyReport({ shortcuts: ["cmd+b"] });
  const user = await renderApp();
  await vi.waitFor(() => {
    expect(screen.getByRole("button", { name: "ショートカットの一覧" }).title).toContain("⌘B");
  });
  await user.keyboard("{Meta>}/{/Meta}");
  expect(screen.queryByRole("alertdialog")).toBeNull();
  await user.keyboard("{Meta>}b{/Meta}");
  expect(list()).toBeDefined();
});

test("a late answer leaves alone the operation that was opened after it was asked for", async () => {
  const user = await start();
  await open(user, "保存");
  const deliver = holdNextAnswer();
  await user.keyboard("{F5}");
  await user.keyboard("{Escape}");
  await open(user, LIST);
  deliver();
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("F5");
  });
  expect(panel()?.textContent).toContain(LIST);
});

test("a file that was changed behind the app is read when the list opens", async () => {
  const user = await start();
  await user.keyboard("{Escape}");
  app.keys = keyReport({ save: ["f5"] });
  await user.keyboard("{Meta>}/{/Meta}");
  await vi.waitFor(() => {
    expect(keyOf("保存").textContent).toBe("F5");
  });
});

test("what the file says and the app does not use is shown", async () => {
  const lost = keyReport(
    { undo: [] },
    {
      unreadable: "expected value at line 1",
      skipped: [{ operation: "gone", why: "no such operation" }],
      kept: "/Users/me/keys.json.unreadable",
    },
    { undo: [{ key: "cmd+z", to: "redo" }] },
  );
  await start(lost);
  const text = list().textContent;
  expect(text).toContain("/Users/me/keys.json が読めない");
  expect(text).toContain("「gone」は使っていません");
  expect(text).toContain("keys.json.unreadable に残しました");
  expect(text).toContain("⌘Z は「やり直す」が使用中");
  expect(screen.getByRole("button", { name: "すべてのキーを既定に戻す…" })).toBeDefined();
});
