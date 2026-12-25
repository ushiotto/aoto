// デバイスを消す: 見出しの場所で確かめ、確認は 1 つだけ。閉じたら、フォーカスは見出しに置く。
import { fireEvent, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { requests, sent } from "./appHarness";
import { openChain, order, panel, press } from "./chainHarness";

vi.mock(import("../api"));

test("removing asks first, with the focus on No", async () => {
  await openChain();
  press("Bass 6 EQ を消す");
  const question = within(panel().getByRole("alertdialog", { name: "Bass 6 EQ を消しますか" }));
  expect(document.activeElement).toBe(question.getByRole("button", { name: "No" }));
  fireEvent.click(question.getByRole("button", { name: "No" }));
  expect(requests()).toEqual([]);
  press("Bass 6 EQ を消す");
  fireEvent.click(panel().getByRole("button", { name: "Yes" }));
  expect(sent()).toEqual({ type: "device_remove", track: { id: 10 }, device: { id: 1006 } });
  await waitFor(() => {
    expect(order()).not.toContain("6 EQ");
  });
});

test("only one question is open, it names its device, and the focus goes to a heading when it closes", async () => {
  await openChain();
  press("Bass 6 EQ を消す");
  press("Bass 7 Saturator を消す");
  const question = panel().getByRole("alertdialog");
  expect(within(question).getByText("Remove 7 Saturator?")).toBeDefined();
  fireEvent.click(within(question).getByRole("button", { name: "No" }));
  expect(document.activeElement).toBe(panel().getByRole("button", { name: "Bass 7 Saturator" }));
  press("Bass 6 EQ を消す");
  fireEvent.click(panel().getByRole("button", { name: "Yes" }));
  await waitFor(() => {
    expect(order()).toHaveLength(6);
  });
  expect(document.activeElement).toBe(panel().getByRole("button", { name: "Bass 6 Saturator" }));
  // いちばんうしろを消したら、前へ。
  press("Bass 6 Saturator を消す");
  fireEvent.click(panel().getByRole("button", { name: "Yes" }));
  await waitFor(() => {
    expect(order()).toHaveLength(5);
  });
  expect(document.activeElement).toBe(panel().getByRole("button", { name: "Bass 5 Gain" }));
});
