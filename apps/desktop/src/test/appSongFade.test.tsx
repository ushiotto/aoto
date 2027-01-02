// 曲の音の配置に、フェードを付けること: 上の角を引く、キー、下の欄。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, holdNextAnswer } from "./appHarness";
import { down, move, settled, up } from "./chainHarness";
import { audioClip, BREAK } from "./clipFixtures";
import { clip } from "./fixtures";
import { boxes, chosen, focusSong, inRow, lane, live, openSong, ROW, sent } from "./songEditor";
import { placement, sound } from "./songRoll";
import { songProject } from "./songTracks";
import { summaryOf } from "./summary";

vi.mock(import("../api"));

const { launch: _, ...SOUND } = summaryOf(audioClip({ id: 2 }));
const { launch: _notes, ...NOTES } = summaryOf(clip({ id: 1 }));

// 1 拍 25 px。1 行めの T1 は、ノートの配置が 0 px から 100 px まで。2 行めの Voice は、音の配置が 200 px から 600 px まで。
const songOf = (fades: [number, number]) => {
  const song = songProject([{ ...placement(1, 0, 4), clip: NOTES }]);
  const placements = [{ ...sound(2, 8, 24, fades), clip: SOUND }];
  const tracks = song.tracks.map((own) => (own.role === "audio" ? { ...own, song: { at: 1, list: placements } } : own));
  return { ...song, tracks, assets: [BREAK] };
};
const PLAIN = songOf([0, 0]);
const SENT = { type: "arrange_fade", track: { id: 99 }, placement: { clip: 2 } };
const voice = () => lane("Voice");
/** `row` 行めの、配置の上の辺のすぐ下。 */
const topOf = (row: number) => ROW * row + 6;
const TOP = topOf(2);
const slopes = () => document.querySelector(".song-slopes")?.getAttribute("d") ?? null;

test("a corner is pulled: the slope and the words follow, and the drop sends one side once", async () => {
  await openSong(PLAIN);
  expect(slopes()).toBeNull();
  answering({ project: songOf([4, 0]) });
  const answer = holdNextAnswer();
  down(voice(), 202, TOP);
  move(voice(), 302, TOP + 30);
  expect([slopes(), live()]).toEqual(["M200.0 20L300.0 0", "入りのフェード 4 拍"]);
  expect([boxes(".song-landing"), sent()]).toEqual([[], []]);
  up(voice(), 302, TOP + 30);
  await settled();
  expect(sent()).toEqual([{ ...SENT, fade_in: 4, fade_out: null }]);
  expect([slopes(), live()]).toEqual(["M200.0 20L300.0 0", ""]);
  await act(async () => {
    answer();
    await settled();
  });
  expect(slopes()).toBe("M200.0 20L300.0 0");
  expect(screen.getByText(/aoto --live arrange-fade --fade-in=4 id:99 clip:2/u)).toBeDefined();
});

test("refused, the slope goes back to what it was", async () => {
  await openSong(songOf([4, 0]));
  answering({ kind: "rejected", message: "no" });
  down(voice(), 300, TOP);
  move(voice(), 400, TOP);
  expect(slopes()).toBe("M200.0 20L400.0 0");
  up(voice(), 400, TOP);
  await settled();
  expect([sent().length, slopes()]).toEqual([1, "M200.0 20L300.0 0"]);
});

test("a press on the corner chooses; below it the edge is trimmed", async () => {
  await openSong(PLAIN);
  down(voice(), 202, TOP);
  up(voice(), 202, TOP);
  await settled();
  expect([sent(), chosen()]).toEqual([[], [["Voice", ["200px", "400px"]]]]);
  down(voice(), 202, inRow(2));
  move(voice(), 302, inRow(2));
  up(voice(), 302, inRow(2));
  await settled();
  expect(sent().map(({ type }) => type)).toEqual(["arrange_trim"]);
});

test("the corner of a placement of notes is its edge", async () => {
  await openSong(PLAIN);
  down(lane(), 98, topOf(1));
  move(lane(), 198, topOf(1));
  up(lane(), 198, topOf(1));
  await settled();
  expect(sent().map(({ type }) => type)).toEqual(["arrange_trim"]);
});

test("Escape lets go of the corner, and nothing is sent", async () => {
  await openSong(PLAIN);
  down(voice(), 202, TOP);
  move(voice(), 302, TOP);
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(slopes()).toBeNull();
  up(voice(), 302, TOP);
  await settled();
  expect(sent()).toEqual([]);
});

/** トラック `name` の、置いたものを選んで、曲の画面でキーを押す。 */
async function chooseAndPress(name: "T1" | "Voice", keys: string) {
  const user = await openSong(PLAIN);
  const [x, y] = { T1: [50, inRow(1)] as const, Voice: [400, inRow(2)] as const }[name];
  down(lane(name), x, y);
  up(lane(name), x, y);
  focusSong();
  await user.keyboard(keys);
  await settled();
  return user;
}

test("the keys move the turns of the chosen one", async () => {
  await chooseAndPress("Voice", "{Alt>}{Meta>}{ArrowRight}{Shift>}{ArrowLeft}{/Shift}{/Meta}{/Alt}");
  expect(sent()).toEqual([
    { ...SENT, fade_in: 4, fade_out: null },
    { ...SENT, fade_in: null, fade_out: 4 },
  ]);
});

test("on notes and on several the keys send nothing and say why", async () => {
  const user = await chooseAndPress("T1", "{Alt>}{Meta>}{ArrowRight}{/Meta}{/Alt}");
  expect(screen.getByText(/フェードを付けられるのは、音の配置だけです/u)).toBeDefined();
  await user.keyboard("{Meta>}a{/Meta}{Alt>}{Meta>}{ArrowRight}{/Meta}{/Alt}");
  await settled();
  expect(screen.getByText(/フェードを付けるのは/u)).toBeDefined();
  expect(sent()).toEqual([]);
});

test("the fields under the song set each side; the reader hears the fades of the chosen one", async () => {
  const user = await openSong(songOf([2, 0]));
  down(voice(), 400, inRow(2));
  up(voice(), 400, inRow(2));
  await settled();
  expect(document.querySelector(".song-over output")?.textContent).toBe("入りのフェード 2 拍");
  expect(voice().textContent).toContain("、入りのフェード 2 拍");
  const field = screen.getByRole("textbox", { name: "終わりのフェード (拍)" });
  await user.clear(field);
  await user.type(field, "1.5{Enter}");
  await settled();
  expect(sent()).toEqual([{ ...SENT, fade_in: null, fade_out: 1.5 }]);
});

test("a placement of notes has no fields for fades", async () => {
  await openSong(PLAIN);
  down(lane(), 50, inRow(1));
  up(lane(), 50, inRow(1));
  await settled();
  expect(screen.queryByRole("textbox", { name: "中身の始まり (拍)" })).not.toBeNull();
  expect(screen.queryByRole("textbox", { name: "入りのフェード (拍)" })).toBeNull();
});
