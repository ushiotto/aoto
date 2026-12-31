// 曲に並べた演奏の「取り消す」: その演奏のほかは、誰の編集も取り消さない。
import { screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { app } from "./appRole";
import { answering, external, holdNextAnswer, renderApp, requests, serve, strictly } from "./appHarness";
import { view } from "./fixtures";
import { performingBecomes, recorded, STAGE } from "./performingHarness";

vi.mock(import("../api"));

const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const bar = () => screen.queryByRole("region", { name: "演奏の結果" });
const UNDO = { op: "dispatch", command: { type: "undo" }, expected_document: view().document, expected_revision: 5 };
const LAID = { revision: 5, dirty: true, song_recorded: recorded({ revision: 5 }) };

/** 演奏が revision 5 で並んだところ。 */
async function laid() {
  serve(view({ project: STAGE }));
  const user = await renderApp();
  performingBecomes(null, LAID);
  return user;
}

test("undo takes the performance back and puts its result away", async () => {
  const user = await laid();
  answering(strictly());
  await user.click(button("取り消す"));
  expect(requests()).toEqual([UNDO]);
  await waitFor(() => {
    expect(bar()).toBeNull();
  });
});

// 送るときの最新の状態を前提にすると、間に入った編集のほうが取り消される。
test("an edit from the CLI that the window has not heard of yet is not undone", async () => {
  const user = await laid();
  answering(strictly());
  // CLI の編集は、もう通っている。知らせは、まだ画面に届いていない。
  external({ revision: 6 }, { op: "dispatch", command: { type: "scene_add", name: "CLI" } }, false);
  await user.click(button("取り消す"));
  expect(requests()).toEqual([UNDO]);
  await screen.findByTitle("revision is 6", { exact: false });
  expect(app.current.revision).toBe(6);
  // 断られたので、結果は残る。取り消すボタンは、もう出ない: いま Undo で戻るのは、CLI の編集。
  expect(bar()).not.toBeNull();
  await waitFor(() => {
    expect(screen.queryByRole("button", { name: "取り消す" })).toBeNull();
  });
});

test("an own edit that is still on its way when undo is pressed is not undone either", async () => {
  const user = await laid();
  answering(strictly());
  const deliver = holdNextAnswer();
  await user.click(button("テンポを上げる"));
  await user.click(button("取り消す"));
  expect(requests()).toHaveLength(1);
  deliver();
  await waitFor(() => {
    expect(requests()).toHaveLength(2);
  });
  expect(requests().at(-1)).toEqual(UNDO);
  expect(app.current.revision).toBe(6);
});
