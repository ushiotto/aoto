// 起動のときに開き直せなかった、前回のプロジェクトの断り。下の帯に出て、文書が替わると消える。
import { screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { NotReopened } from "../types";
import { external, NEXT_DOC, renderApp, serve } from "./appHarness";
import { app } from "./appRole";
import { recoverable, view } from "./fixtures";

vi.mock(import("../api"));

const PATH = "/Music/night.aoto";
const GONE: NotReopened = { path: PATH, why: { kind: "missing" } };
const line = () => screen.queryByText(/^前回の「night\.aoto」を開いていません/u);

test("the line comes when the app tells it after the start, and goes with the document", async () => {
  serve(view());
  await renderApp();
  expect(line()).toBeNull();
  external({ not_reopened: GONE }, { op: "show" });
  await waitFor(() => {
    expect(line()).not.toBeNull();
  });
  const { not_reopened: _, ...replaced } = app.current;
  app.current = { ...replaced, document: NEXT_DOC };
  external({}, { op: "new" });
  await waitFor(() => {
    expect(line()).toBeNull();
  });
});

test("with unsaved work of the same file there is one dialog and no line beside it", async () => {
  serve(view({ not_reopened: GONE, recovery: [recoverable({ path: PATH })], recovery_bytes: 100 }));
  await renderApp();
  expect(await screen.findAllByRole("alertdialog")).toHaveLength(1);
  expect(line()).toBeNull();
});
