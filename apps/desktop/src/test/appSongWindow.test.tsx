// 曲の画面: 切り替え、行と音の出所、まだ届いていない曲と空の曲の違い、拡大と、再生位置へ動くボタン。依頼は、1 つも送らない。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Playhead, Project, View } from "../types";
import { external, renderApp, requests, serve } from "./appHarness";
import { advance, forWindow } from "./appRole";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { placement } from "./songRoll";

vi.mock(import("../api"));

const { song: _, ...PLAIN } = track({ clips: [clip({ name: "Riff" }), null] });
const BASS = { ...PLAIN, song: { at: 1, placements: [placement(60, 0, 8), placement(61, 8, 16)] } };
const LEAD = { ...track({ id: 11, name: "Lead" }), song: { at: 1, placements: [placement(62, 16, 32)] } };
const PAD = track({ id: 12, name: "Pad" });
const ROOM = track({ id: 13, name: "Room", role: "return" });
const SONG: Project = { ...project({ tracks: [] }), tracks: [BASS, LEAD, PAD, ROOM] };
const playing = (change: Partial<Playhead>): Partial<View> => ({ playhead: { ...view().playhead, ...change } });

async function openSong(start: Partial<View> = {}) {
  serve({ ...view({ project: SONG }), ...start });
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Song" }));
  return user;
}
const page = () => screen.getByRole("main", { name: "曲" });
const pressed = (name: string) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
const names = () =>
  within(page())
    .getAllByRole("listitem")
    .map(({ textContent }) => textContent);
/** ホイールを回す。画面が使ったら (欄をスクロールさせなければ) true。 */
const turned = (init: WheelEventInit) => !fireEvent.wheel(within(page()).getByTitle("Bass"), init);
const slot = () => screen.getByRole("button", { name: "Bass シーン1 Riff" });
const rowOf = (name: string) => within(page()).getByTitle(name).closest<HTMLElement>(".song-row");

test("the two buttons and the keys switch the page, say which one is open, and send nothing", async () => {
  const user = await openSong();
  expect([pressed("Session"), pressed("Song")]).toEqual(["false", "true"]);
  expect(names()).toEqual(["C60", "C61", "C62"]);
  await user.keyboard("{Meta>}1{/Meta}");
  expect(screen.queryByRole("main", { name: "曲" })).toBeNull();
  expect([pressed("Session"), pressed("Song")]).toEqual(["true", "false"]);
  await user.keyboard("{Meta>}2{/Meta}");
  expect(page()).toBeDefined();
  expect(requests()).toEqual([]);
});

test("the chosen clip stays chosen through the song and back, and the focus is never lost", async () => {
  serve(view({ project: SONG }));
  const user = await renderApp();
  await user.click(slot());
  await settled();
  act(() => {
    slot().focus();
  });
  await user.keyboard("{Meta>}2{/Meta}");
  await settled();
  expect(document.activeElement).not.toBe(document.body);
  expect(rowOf("Bass")?.className).toContain("selected");
  await user.keyboard("{Meta>}1{/Meta}");
  await settled();
  expect(document.activeElement).not.toBe(document.body);
  expect(slot().className).toContain("selected");
});

test("choosing all in a song without placements leaves the chosen clip", async () => {
  serve(view({ project: { ...SONG, tracks: [PLAIN] } }));
  const user = await renderApp();
  await user.click(slot());
  await user.click(screen.getByRole("button", { name: "Song" }));
  act(() => {
    page().focus();
  });
  await user.keyboard("{Meta>}a{/Meta}");
  expect(rowOf("Bass")?.className).toContain("selected");
});

test("tracks that hold placements have a row; one away from the song says so and how to return", async () => {
  await openSong(
    playing({
      sources: [
        { track: 11, source: "session", next: "song", target: 16 },
        { track: 12, source: "stopped", next: null, target: null },
      ],
    }),
  );
  expect(within(page()).queryByTitle("Room")).toBeNull();
  expect(rowOf("Bass")?.className).not.toContain("away");
  const lead = rowOf("Lead");
  expect(lead?.className).toContain("away");
  expect(lead?.textContent).toContain("SESSION");
  expect(lead?.textContent).toContain("→ SONG 5:1:000");
  expect(screen.getByText("STOPPED").closest("[title]")?.getAttribute("title")).toContain("曲の配置を鳴らしていない");
});

test("a song that has not come yet is told from an empty one, until it is read", async () => {
  await openSong();
  // 並びの入った知らせは届かず、次の知らせには、番号だけが付く。
  const longer = { ...PAD, song: { at: 2, placements: [placement(63, 0, 4)] } };
  forWindow(advance({ revision: 1, project: { ...SONG, tracks: [BASS, LEAD, longer, ROOM] } }));
  act(() => {
    external({ revision: 1 }, { op: "audio_restart" });
  });
  expect(rowOf("Pad")?.textContent).toContain("曲を読んでいます");
  expect(rowOf("Lead")?.textContent).not.toContain("曲を読んでいます");
  await settled();
  expect(rowOf("Pad")?.textContent).not.toContain("曲を読んでいます");
  expect(names()).toContain("C63");
});

test("a song none of which has come yet is not called empty", async () => {
  const [bass, longer] = [PLAIN, { ...PAD, song: { at: 2, placements: [placement(63, 0, 4)] } }];
  await openSong({ project: { ...SONG, tracks: [bass, PAD] } });
  forWindow(advance({ revision: 1, project: { ...SONG, tracks: [bass, longer] } }));
  act(() => {
    external({ revision: 1 }, { op: "audio_restart" });
  });
  expect(rowOf("Pad")?.textContent).toContain("曲を読んでいます");
  expect(screen.queryByText(/^曲はまだ空です/u)).toBeNull();
  await settled();
  expect(names()).toEqual(["C63"]);
});

test("an empty song says how to begin, and a new document opens on the session", async () => {
  await openSong({ project: { ...SONG, tracks: [PLAIN, PAD] } });
  expect(within(page()).getByText(/^曲はまだ空です/u)).toBeDefined();
  expect(screen.queryByText(/空のスロット/u)).toBeNull();
  act(() => {
    external({ document: "00000000000000a1.1", revision: 0 }, { op: "audio_restart" });
  });
  expect(screen.queryByRole("main", { name: "曲" })).toBeNull();
});

test("zooming shows a part, its place is kept through the session, and the whole comes back", async () => {
  const user = await openSong(playing({ beats: 30 }));
  await user.click(screen.getByRole("button", { name: "曲を拡大" }));
  // 全体 32 拍の、真ん中の 16 拍。
  expect(names()).toEqual(["C61", "C62"]);
  await user.click(screen.getByRole("button", { name: "Session" }));
  await user.click(screen.getByRole("button", { name: "Song" }));
  expect(names()).toEqual(["C61", "C62"]);
  await user.click(screen.getByRole("button", { name: "再生位置へ動く" }));
  expect(names()).toEqual(["C62"]);
  act(() => {
    page().focus();
  });
  expect(document.activeElement).toBe(page());
  await user.keyboard("0");
  expect(names()).toEqual(["C60", "C61", "C62"]);
});

test("a part of one song is not looked at in the next document", async () => {
  const user = await openSong();
  await user.click(screen.getByRole("button", { name: "曲を拡大" }));
  expect(names()).toEqual(["C61", "C62"]);
  act(() => {
    external({ document: "00000000000000a1.1", revision: 0 }, { op: "audio_restart" });
  });
  await settled();
  await user.click(screen.getByRole("button", { name: "Song" }));
  expect(names()).toEqual(["C60", "C61", "C62"]);
});

test("the wheel moves the sight across and with Command zooms it; up and down is left to the rows", async () => {
  await openSong();
  expect(turned({ deltaY: 40 })).toBe(false);
  expect(turned({ deltaY: -400, metaKey: true })).toBe(true);
  expect(names()).toHaveLength(3);
  expect(turned({ deltaX: 40 })).toBe(true);
});
