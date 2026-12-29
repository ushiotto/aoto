// 曲に置いたものの端を引くことと、キーで消すこと。
import { act } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, holdNextAnswer } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { boxes, chosen, focusSong, inRow, lane, live, names, openSong, sent } from "./songEditor";

vi.mock(import("../api"));

test("an edge is pulled on its own: the preview, one trim on release, drawn until the answer", async () => {
  await openSong();
  const answer = holdNextAnswer();
  down(lane(), 602, inRow(1));
  move(lane(), 302, inRow(1));
  expect([boxes(".song-landing"), boxes(".song-lost"), live()]).toEqual([
    [["300px", "500px"]],
    [["300px", "100px"]],
    "1 つを切る",
  ]);
  up(lane(), 302, inRow(1));
  await settled();
  expect(sent()).toEqual([{ type: "arrange_trim", track: { id: 10 }, placement: { clip: 3 }, start: 12, end: 32 }]);
  expect(names("T1")).toEqual([
    ["C1", "0px"],
    ["C2", "200px"],
    ["C3", "300px"],
  ]);
  await act(async () => {
    answer();
    await settled();
  });
});

/** `x` px の配置を押して選び、曲の画面でキーを押す。 */
async function chooseIn(user: Awaited<ReturnType<typeof openSong>>, x: number, keys: string) {
  down(lane(), x, inRow(1));
  up(lane(), x, inRow(1));
  focusSong();
  await user.keyboard(keys);
  await settled();
}
const chooseAndPress = async (x: number, keys: string) => {
  await chooseIn(await openSong(), x, keys);
};
const removed = (clip: number) => ({ type: "arrange_remove", track: { id: 10 }, placement: { clip } });

test("Delete removes the chosen one and goes to the next", async () => {
  await chooseAndPress(300, "{Delete}");
  expect(sent()).toEqual([removed(2)]);
  expect(chosen()).toEqual([["T1", ["600px", "200px"]]]);
});

test("Delete on the last one goes to the one before", async () => {
  await chooseAndPress(700, "{Backspace}");
  expect(sent()).toEqual([removed(3)]);
  expect(chosen()).toEqual([["T1", ["200px", "200px"]]]);
});

test("Delete again, before the answer, removes the next one", async () => {
  await chooseAndPress(100, "{Delete}{Delete}");
  expect(sent()).toEqual([removed(1), removed(2)]);
});

test("with nothing chosen Delete does nothing", async () => {
  const user = await openSong();
  focusSong();
  await user.keyboard("{Delete}");
  await settled();
  expect(sent()).toEqual([]);
});

test("a refused Delete chooses it again", async () => {
  const user = await openSong();
  down(lane(), 300, inRow(1));
  up(lane(), 300, inRow(1));
  answering({ kind: "rejected", message: "no" });
  focusSong();
  await user.keyboard("{Delete}");
  await settled();
  expect(sent()).toEqual([removed(2)]);
  expect(chosen()).toEqual([["T1", ["200px", "200px"]]]);
});

test("Delete twice at the end goes back past the one that is about to go", async () => {
  const user = await openSong();
  const answer = holdNextAnswer();
  await chooseIn(user, 300, "{Delete}{Delete}");
  expect(sent()).toEqual([removed(2)]);
  expect(chosen()).toEqual([["T1", ["0px", "200px"]]]);
  await act(async () => {
    answer();
    await settled();
  });
  expect(sent()).toEqual([removed(2), removed(3)]);
});

test("a refused Delete leaves what was chosen in the meantime", async () => {
  const user = await openSong();
  answering({ kind: "rejected", message: "no" });
  const answer = holdNextAnswer();
  await chooseIn(user, 300, "{Delete}");
  await chooseIn(user, 100, "{Shift}");
  await act(async () => {
    answer();
    await settled();
  });
  expect(sent()).toEqual([removed(2)]);
  expect(chosen()).toEqual([["T1", ["0px", "200px"]]]);
});

test("one whose Delete was refused is a neighbour again", async () => {
  const user = await openSong();
  answering({ kind: "rejected", message: "no" });
  await chooseIn(user, 300, "{Delete}");
  await chooseIn(user, 100, "{Delete}");
  expect(sent()).toEqual([removed(2), removed(1)]);
  // 1 も断られて、選び直された。次に消すと、2 へ移る。
  answering({});
  await chooseIn(user, 100, "{Delete}");
  expect(chosen()).toEqual([["T1", ["200px", "200px"]]]);
});
