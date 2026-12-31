// 曲の配置を選んで、下の欄で中身を開くこと。
import { act, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Clip, Project } from "../types";
import { external, renderApp, requests, serve } from "./appHarness";
import { down, settled, up } from "./chainHarness";
import { clip, note, playhead, project, track, view } from "./fixtures";
import { summaryOf } from "./summary";

vi.mock(import("../api"));

/** 曲に置いたクリップ。中身は、本物と同じく、開いたときにだけ届く。 */
const own = (id: number, name: string, start: number, end: number) => {
  const { launch: _, ...placed } = summaryOf(clip({ id, name, notes: [note({ id: id * 10, pitch: 60 })] }));
  return { start, end, offset: 0, fade_in: 0, fade_out: 0, clip: placed };
};
const withSong = (id: number, name: string, ...placements: ReturnType<typeof own>[]) => {
  const { song: _, ...plain } = track({ id, name, clips: [clip({ id: id * 100, name: `Slot ${name}` }), null] });
  return { ...plain, song: { at: 1, placements } };
};
const BASS = withSong(10, "Bass", own(60, "Intro", 0, 8), own(61, "Verse", 8, 16));
const LEAD = withSong(11, "Lead", own(62, "Solo", 8, 32));
const BASE_LENGTH = BASS.song.placements[1]?.clip.length_beats ?? 0;
const SONG: Project = project({ tracks: [BASS, LEAD] });

async function openSong(song = SONG) {
  serve(view({ project: song }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Song" }));
  return user;
}
/** `name` の行の、左から `x` px を押す (32 拍 = 800 px)。 */
async function pressLane(name: string, x: number) {
  const list = screen.getByRole("list", { name: new RegExp(`^${name} の曲`, "u") });
  down(list, x);
  up(list, x);
  await settled();
}
const panel = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>(".roll-place");
  if (found === null) throw new Error("下の欄がありません");
  return found;
};
const title = () => panel().querySelector("strong")?.textContent;
/** 送ったもの。クリップを読むだけの依頼は、別の口なので入らない。 */
const sentCommands = () => requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
const song = () => screen.getByRole("main", { name: "曲" });

test("a click opens the notes of a placement below, sends no command and hides what a placement does not have", async () => {
  await openSong();
  await pressLane("Bass", 300);
  expect(title()).toBe("Bass › Verse");
  expect(document.querySelectorAll(".song-chosen")).toHaveLength(1);
  expect(panel().querySelectorAll(".note")).toHaveLength(1);
  for (const gone of ["クリップ削除", "フォローアクション"])
    expect(within(panel()).queryByRole("button", { name: gone })).toBeNull();
  expect(within(panel()).queryByRole("combobox", { name: "鳴っているときの起動" })).toBeNull();
  expect(sentCommands()).toEqual([]);
  // 空いたところは、選んでいるものを変えない。
  await pressLane("Bass", 700);
  expect(title()).toBe("Bass › Verse");
});

test("an edit of the open placement names its clip", async () => {
  const user = await openSong();
  await pressLane("Bass", 300);
  await user.click(within(panel()).getByRole("button", { name: "全消去" }));
  await settled();
  expect(sentCommands()).toEqual([{ type: "notes_clear", track: { id: 10 }, scene: { clip: 61 } }]);
});

test("the arrows choose, Enter goes to the notes, Escape gives the choice up", async () => {
  const user = await openSong();
  act(() => {
    song().focus();
  });
  await user.keyboard("{ArrowRight}");
  await settled();
  expect(title()).toBe("Bass › Intro");
  await user.keyboard("{ArrowRight}{ArrowDown}");
  await settled();
  expect(title()).toBe("Lead › Solo");
  expect(document.activeElement).toBe(song());
  await user.keyboard("{Enter}");
  expect(panel().contains(document.activeElement)).toBe(true);
  act(() => {
    song().focus();
  });
  await user.keyboard("{Escape}");
  await settled();
  expect([title(), document.activeElement]).toEqual([undefined, song()]);
  expect(sentCommands()).toEqual([]);
});

const without = (kept: Clip["id"][]): Project =>
  project({
    tracks: [
      { ...BASS, song: { at: 2, placements: BASS.song.placements.filter(({ clip: { id } }) => kept.includes(id)) } },
      LEAD,
    ],
  });

test("when the open placement is gone the panel closes and the focus is on the song", async () => {
  await openSong();
  await pressLane("Bass", 300);
  act(() => {
    panel().querySelector("section")?.focus();
  });
  act(() => {
    external({ project: without([60]), revision: 1 }, { op: "show" });
  });
  await settled();
  expect([title(), document.querySelector(".song-chosen")]).toEqual([undefined, null]);
  expect(document.activeElement).toBe(song());
});

test("Undo of the removal opens the placement again, and leaves the focus where it is", async () => {
  await openSong();
  await pressLane("Bass", 300);
  act(() => {
    external({ project: without([60]), revision: 1 }, { op: "show" });
  });
  await settled();
  const elsewhere = screen.getByRole("button", { name: "Session" });
  act(() => {
    elsewhere.focus();
  });
  act(() => {
    external({ project: SONG, revision: 2 }, { op: "show" });
  });
  await settled();
  expect([title(), document.querySelectorAll(".song-chosen").length]).toEqual(["Bass › Verse", 1]);
  expect(document.activeElement).toBe(elsewhere);
});

/** 曲が `beats` 拍めにいるときの、開いている中身の縦線。`away` は、曲から離れているトラック。 */
async function lineAt(beats: number, ...away: number[]) {
  const sources = away.map((id) => ({ track: id, source: "session" as const, next: null, target: null }));
  act(() => {
    external({ playhead: playhead({ beats, rolling: true, sources }) }, { op: "show" });
  });
  await settled();
  return panel().querySelector<HTMLElement>(".clip-playhead")?.style.left;
}

test("the notes of a placement show where the song is, only while it is heard there", async () => {
  await openSong();
  await pressLane("Bass", 300);
  // Verse は 8 拍めから。中身は 4 拍をくり返す。
  expect(await lineAt(13)).toBe("25%");
  expect(await lineAt(13, 10)).toBeUndefined();
  expect(await lineAt(13, 11)).toBe("25%");
  expect(await lineAt(5)).toBeUndefined();
});

test("the length of a placement is that of its content, and the button says so", async () => {
  const user = await openSong();
  await pressLane("Bass", 300);
  const twice = within(panel()).getByRole("button", { name: "長さ ×2" });
  expect(twice.title).toContain("曲の中の始まりと終わりは動きません");
  await user.click(twice);
  await settled();
  expect(sentCommands()).toEqual([
    { type: "clip_set_length", track: { id: 10 }, scene: { clip: 61 }, beats: BASE_LENGTH * 2 },
  ]);
});

test("on the page of the session, Delete leaves the placement that is open", async () => {
  const user = await openSong();
  await pressLane("Bass", 300);
  await user.click(screen.getByRole("button", { name: "Session" }));
  act(() => {
    document.querySelector<HTMLElement>("main.session")?.focus();
  });
  await user.keyboard("{Delete}");
  await settled();
  expect([title(), sentCommands()]).toEqual(["Bass › Verse", []]);
});

test("the offset of the open placement is typed in beats, and only sent when it is changed", async () => {
  const user = await openSong();
  await pressLane("Bass", 300);
  const field = within(panel()).getByRole<HTMLInputElement>("textbox", { name: "中身の始まり (拍)" });
  await user.click(field);
  await user.keyboard("{Enter}");
  expect([field.value, sentCommands()]).toEqual(["0", []]);
  await user.clear(field);
  await user.keyboard("1.5{Enter}");
  await settled();
  expect(sentCommands()).toEqual([{ type: "arrange_offset", track: { id: 10 }, placement: { clip: 61 }, beats: 1.5 }]);
});
