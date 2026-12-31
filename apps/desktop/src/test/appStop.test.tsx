// 前の操作の答えが返らなくても、停止は届く。止めたので鳴らさなかったことは、失敗として見せない。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, holdNextAnswer, renderApp, requests, serve } from "./appHarness";
import type { Refusal } from "../types";
import { view } from "./fixtures";

vi.mock(import("../api"));

const STOP = { op: "dispatch", command: { type: "transport_stop" } };

const going = () => {
  const { runtime } = view();
  return view({ runtime: { ...runtime, transport: { ...runtime.transport, playing: true } } });
};

beforeEach(() => {
  serve(going());
});

const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

test.each([
  ["the button", () => press("停止")],
  ["the space key", () => fireEvent.keyDown(document.body, { key: " ", code: "Space" })],
])("%s stops the song while an edit waits for its answer", async (_, stop) => {
  await renderApp();
  const deliver = holdNextAnswer();
  press("テンポを上げる");
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(1);
  });
  stop();
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(2);
  });
  expect(requests()[1]).toEqual(STOP);
  deliver();
  await vi.waitFor(() => {
    expect(screen.queryByText("応答待ち…")).toBeNull();
  });
});

test("a start refused because the sound was stopped is told quietly", async () => {
  await renderApp();
  const silenced: Refusal = { kind: "rejected", message: "the sound was stopped", app: { name: "silenced" } };
  answering(() => silenced);
  press("再生");
  const told = await screen.findByText(/頼んだあとに音を止めた/u);
  expect(told.className).toContain("dim");
  expect(told.className).not.toContain("error");
});
