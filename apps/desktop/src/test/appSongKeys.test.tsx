// 選んだ配置を、キーで直すこと: 切るものがあれば、1 回めは見せるだけ。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { PlacementSummary, Playhead } from "../types";
import { answering, external, holdNextAnswer } from "./appHarness";
import { down, settled, up } from "./chainHarness";
import { view } from "./fixtures";
import { boxes, chosen, FIRST, focusSong, inRow, lane, live, openSong, SECOND, sent } from "./songEditor";
import { placement } from "./songRoll";
import { songProject } from "./songTracks";

vi.mock(import("../api"));

/** `x` px の配置を選んで、曲の画面へ。 */
async function choosing(x: number) {
  const user = await openSong();
  down(lane(), x, inRow(1));
  up(lane(), x, inRow(1));
  focusSong();
  await settled();
  return async (keys: string) => {
    await user.keyboard(keys);
    await settled();
  };
}
const COPY = "{Meta>}d{/Meta}";
const STEP = "{Alt>}{ArrowRight}{/Alt}";
const hatched = () => boxes(".song-lost");
const on = (clip: number) => ({ track: { id: 10 }, placement: { clip } });
const copyOf = (clip: number) => ({ type: "arrange_duplicate", ...on(clip), at: null });
const withCopies = (...more: PlacementSummary[]) => songProject([...FIRST, ...more], SECOND);

test("a copy that cuts nothing goes at the first press, and is chosen", async () => {
  const press = await choosing(700);
  answering({ project: withCopies(placement(9, 32, 40)) });
  await press(COPY);
  expect(sent()).toEqual([copyOf(3)]);
  expect(chosen()).toHaveLength(1);
  await press(COPY);
  expect(sent()).toEqual([copyOf(3), copyOf(9)]);
});

test("pressed again before the answer, it copies the copy", async () => {
  const press = await choosing(700);
  const answer = holdNextAnswer();
  const copies = [[placement(9, 32, 40)], [placement(9, 32, 40), placement(12, 40, 48)], []];
  answering(() => ({ project: withCopies(...copies.splice(0, 1).flat()) }));
  await press(COPY + COPY);
  expect(sent()).toEqual([copyOf(3)]);
  await act(async () => {
    answer();
    await settled();
  });
  expect(sent()).toEqual([copyOf(3), copyOf(9)]);
  await press("{Delete}");
  expect(sent().at(-1)).toEqual({ type: "arrange_remove", ...on(12) });
});

test("one that would cut only shows it at the first press; the second does it", async () => {
  const press = await choosing(100);
  await press(COPY);
  expect(sent()).toEqual([]);
  expect([hatched(), live()]).toEqual([[["200px", "200px"]], "1 つを消す・もう 1 度押すと決まる"]);
  await press(COPY);
  expect(sent()).toEqual([copyOf(1)]);
  expect([hatched(), live()]).toEqual([[], ""]);
});

test("Escape drops what waits and keeps the choice; the next press only shows again", async () => {
  const press = await choosing(100);
  await press(COPY);
  await press("{Escape}");
  expect([hatched(), chosen().length]).toEqual([[], 1]);
  await press(COPY);
  expect([sent(), hatched().length]).toEqual([[], 1]);
  await press("{Escape}{Escape}");
  expect(chosen()).toEqual([]);
});

test.each([
  ["another key of the song", "="],
  ["another edit", STEP],
])("%s in between makes the next press a first one", async (_, between) => {
  const press = await choosing(100);
  await press(COPY);
  await press(between);
  await press(COPY);
  expect(sent()).toEqual([]);
});

test("a held key never counts as the second press", async () => {
  const press = await choosing(300);
  await press("{Alt>}{ArrowLeft}");
  const again = { key: "ArrowLeft", altKey: true };
  for (let count = 0; count < 3; count += 1) fireEvent.keyDown(screen.getByRole("main"), { ...again, repeat: true });
  await settled();
  expect([sent(), hatched().length]).toEqual([[], 1]);
  fireEvent.keyDown(screen.getByRole("main"), again);
  await settled();
  expect(sent()).toEqual([{ type: "arrange_move", ...on(2), start: 4, to_track: null }]);
});

test.each([
  [
    "the focus",
    () => {
      screen.getByRole("button", { name: "Session" }).focus();
      focusSong();
    },
  ],
  [
    "the song",
    () => {
      external(
        { project: songProject([placement(1, 0, 8), placement(2, 8, 12)], SECOND), revision: 1 },
        { op: "show" },
      );
    },
  ],
  [
    "a press on the page",
    () => {
      down(lane("T2"), 10, inRow(2));
      up(lane("T2"), 10, inRow(2));
    },
  ],
])("%s ends the wait", async (_, change) => {
  const press = await choosing(100);
  await press(COPY);
  expect(hatched()).toHaveLength(1);
  act(change);
  await settled();
  expect(hatched()).toEqual([]);
});

test("a row of steps goes on from where the one before ended", async () => {
  const press = await choosing(300);
  const answer = holdNextAnswer();
  const moved = songProject([placement(1, 0, 8), placement(2, 12, 20), placement(3, 24, 32)], SECOND);
  answering({ project: moved });
  await press(STEP + STEP);
  await act(async () => {
    answer();
    await settled();
  });
  expect(sent()).toMatchObject([{ start: 12 }, { start: 16 }]);
});

const stoppedAt = (beats: number): Playhead => ({ ...view().playhead, beats });
test("a split is at the playhead; outside it the reason is said and nothing goes", async () => {
  const press = await choosing(300);
  act(() => {
    external({ playhead: stoppedAt(10.5) }, { op: "show" });
  });
  await press("{Meta>}e{/Meta}");
  expect(sent()).toEqual([{ type: "arrange_split", ...on(2), at: 10.5 }]);
  act(() => {
    external({ playhead: stoppedAt(20) }, { op: "show" });
  });
  await press("{Meta>}e{/Meta}");
  expect(sent()).toHaveLength(1);
  expect(screen.getByText(/再生位置が、選んだ配置の中にありません/u)).toBeDefined();
});
