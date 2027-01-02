// トラックのバウンス: 行き先の面のボタン、ダイアログで選ぶこと、始まったら閉じること、結果の帯と「見る」。
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { BounceOrder, BounceReport, Job, Request, Track, View } from "../types";
import { answering, endJob, external, live, NEXT_DOC, renderApp, requests, seen, serve, tellJob } from "./appHarness";
import { settled } from "./chainHarness";
import { bus, clip, project, track, view } from "./fixtures";
import { placement } from "./songRoll";

vi.mock(import("../api"));

const RIFF = clip({ id: 50, name: "Riff", length_beats: 4 });
const BASS: Track = {
  ...track({ id: 10, name: "Bass", clips: [RIFF, null] }),
  song: { at: 1, list: [placement(60, 0, 8)] },
};
const LEAD = track({ id: 11, name: "Lead", clips: [null, null] });
const SONG = project({ tracks: [] });
const START = view({ project: { ...SONG, tracks: [BASS, LEAD, bus("return", { id: 12, name: "Echo" })] } });

const TAPE = track({ id: 20, name: "Bass (bounced)", role: "audio", clips: [clip({ id: 70, name: "Riff" }), null] });
const DONE: BounceReport = {
  asset: 40,
  track: 20,
  sample_rate: 48000,
  frames: 96000,
  peak_db: -3.2,
  samples_over_0db: 0,
  follows_tempo: true,
  follow_left: false,
};
const JOB: Job = { id: "00000000000000a1.9", kind: "bounce", state: "running", done_bytes: 0 };
const CLIP: BounceOrder = {
  track: { id: 10 },
  what: { type: "clip", scene: { id: 1 }, turns: 1, settled: false },
  replace: false,
};
const requestOf = (order: BounceOrder): Request => ({ op: "bounce", order, ...seen() });
/** できたあとの、変わるところ。 */
const made = (tape: Track, report: Partial<BounceReport> = {}, tracks = [BASS, tape, LEAD]): Partial<View> => ({
  project: { ...SONG, tracks },
  revision: 1,
  bounced: { ...DONE, ...report },
});

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = async (name: string | RegExp) => {
  fireEvent.click(button(name));
  await settled();
};
const dialog = () => within(screen.getByRole("alertdialog"));
const news = () => screen.queryByRole("region", { name: "トラックのバウンス" });
/** なくしたものを、画面で言っている回数。 */
const lostSaid = () => document.body.textContent.split("MIDI の割り当て 1 個が消えた").length - 1;
const sent = () => requests().filter(({ op }) => op === "bounce");

/** `name` の行き先の面を開いた画面。 */
const panelOf = async (name: string) => {
  serve(START);
  const user = await renderApp();
  await press(`${name} のデバイスチェーン`);
  await press("行き先の面");
  return user;
};
const open = async () => {
  const user = await panelOf("Bass");
  await press("Bass をバウンスする");
  return user;
};
/** バウンスを始めて、`change` で終える。 */
const finish = async (change: Parameters<typeof endJob>[2]) => {
  answering({ started: JOB.id, job: JOB });
  await press("バウンス");
  endJob(JOB.id, requestOf(CLIP), change);
  await settled();
};

test("a clip is bounced from the panel of its track, and the news stays until it is put away", async () => {
  await open();
  expect(dialog().getByText("書く長さ: 4 拍 · 0:02.0")).toBeDefined();
  answering({ started: JOB.id, job: JOB });
  await press("バウンス");
  expect(sent()).toEqual([requestOf(CLIP)]);
  expect(screen.queryByRole("alertdialog")).toBeNull();
  tellJob({ ...JOB, done_bytes: 1048576, total_bytes: 4194304 });
  expect(screen.getByRole("group", { name: "トラックのバウンス" }).textContent).toContain("25%");
  expect(news()).toBeNull();
  endJob(JOB.id, requestOf(CLIP), made(TAPE, { scene: 1 }));
  await settled();
  expect(news()?.textContent).toContain("Bass (bounced) を作りました · 0:02.0 · ピーク -3.2 dB");
  expect(news()?.textContent).toContain("Undo 1 回で戻る");
  act(() => {
    external({ revision: 2 }, { op: "show" });
  });
  expect(news()?.textContent).not.toContain("Undo 1 回で戻る");
  await press("バウンスの結果を片づける");
  expect(news()).toBeNull();
});

test("the choices go into the request and into the line below, and the rate is kept for the next time", async () => {
  const user = await open();
  await press("最後の 1 周だけ");
  expect(dialog().getByText(/4 拍 · 0:02.0 \(4 周鳴らして/u)).toBeDefined();
  await press("もとのトラックを消す");
  expect(dialog().getByText(/MIDI の割り当ても消え/u)).toBeDefined();
  fireEvent.change(dialog().getByRole("combobox", { name: "バウンスのサンプルレート" }), {
    target: { value: "44100" },
  });
  const turns = dialog().getByRole("textbox", { name: "鳴らす周の数" });
  await user.clear(turns);
  await user.type(turns, "3{Enter}");
  await press("バウンス");
  const what = { type: "clip", scene: { id: 1 }, turns: 3, settled: true } as const;
  expect(sent()).toEqual([requestOf({ ...CLIP, what, replace: true, sample_rate: 44100 })]);
  expect(document.body.textContent).toContain(
    live("bounce --turns=3 --settled --replace --sample-rate=44100 id:10 id:1"),
  );
  await press("Bass をバウンスする");
  expect(dialog().getByRole<HTMLSelectElement>("combobox", { name: "バウンスのサンプルレート" }).value).toBe("44100");
  expect(button("もとのトラックを消す").getAttribute("aria-pressed")).toBe("false");
});

test("a refusal stays in the dialog, a cancelled job says nothing, and a failed one says why", async () => {
  await open();
  answering({ kind: "rejected", message: "the bounce would be silent" });
  await press("バウンス");
  expect(dialog().getByRole("alert").textContent).toContain("the bounce would be silent");
  await finish({ kind: "cancelled", message: "cancelled" });
  expect([screen.queryByRole("alertdialog"), news()]).toEqual([null, null]);
  await press("Bass をバウンスする");
  await finish({ kind: "rejected", message: "disk is full" });
  expect(news()?.textContent).toContain("Bass をバウンスできませんでした");
  expect(news()?.textContent).toContain("disk is full");
  expect(
    within(screen.getByRole("region", { name: "トラックのバウンス" })).queryByRole("button", { name: "見る" }),
  ).toBeNull();
});

test("the new clip is selected and focused only when asked for", async () => {
  await open();
  await finish(made(TAPE, { scene: 1 }));
  expect(document.querySelector('[data-slot="20/1"][aria-pressed="true"]')).toBeNull();
  await press("見る");
  expect(document.activeElement).toBe(document.querySelector('[data-slot="20/1"]'));
  // もう無ければ (Undo した)、見せるものもない。
  act(() => {
    external({ project: START.project, revision: 2 }, { op: "show" });
  });
  expect(screen.queryByRole("button", { name: "見る" })).toBeNull();
});

test("the new placement is shown on the song page, whichever page is open", async () => {
  await open();
  const { scene: _, ...report } = { ...DONE, scene: 1 };
  await finish(made({ ...TAPE, song: { at: 1, list: [placement(71, 0, 8)] } }, report));
  await press("見る");
  await waitFor(() => {
    expect(document.querySelectorAll(".song-chosen")).toHaveLength(1);
  });
  expect(document.activeElement).toBe(screen.getByRole("main", { name: "曲" }));
});

test("a placement that was made out of sight is brought into sight", async () => {
  await panelOf("Bass");
  await press("Song");
  await press("曲を拡大");
  await press("曲を拡大");
  const { scene: _, ...report } = { ...DONE, scene: 1 };
  await press("Bass をバウンスする");
  await finish(made({ ...TAPE, song: { at: 1, list: [placement(71, 0, 0.5)] } }, report));
  await press("見る");
  // 見ている範囲の外にあるものは、描かない。
  expect(document.querySelectorAll(".song-chosen")).toHaveLength(1);
});

test("what the removed track took with it is said once: in the news, and in the bar below when that is gone", async () => {
  await open();
  const lost = {
    source: { input: null, channel: 1, control: { cc: 7 } },
    target: { type: "track_mix", track: 10, param: "volume_db" },
    track: "Bass",
    name: null,
  } as const;
  await finish({ ...made(TAPE, { scene: 1 }, [TAPE, LEAD]), dropped_mappings: [lost] });
  expect(news()?.textContent).toContain("MIDI の割り当て 1 個が消えた");
  expect(lostSaid()).toBe(1);
  await press("バウンスの結果を片づける");
  expect(lostSaid()).toBe(1);
});

test("what cannot start says why, and buses have no bounce", async () => {
  await panelOf("Lead");
  await press("Lead をバウンスする");
  expect(dialog().getByText(/曲に何も置いていません/u)).toBeDefined();
  expect(dialog().getByRole("button", { name: "バウンス" }).getAttribute("aria-disabled")).toBe("true");
  await press("バウンス");
  tellJob(JOB);
  expect(dialog().getByText(/ほかの仕事が進んでいます/u)).toBeDefined();
  expect(sent()).toEqual([]);
  tellJob(null);
  await press("閉じる (Esc)");
  await press("Echo のデバイスチェーン");
  expect(screen.queryByRole("button", { name: /バウンスする/u })).toBeNull();
});

test("the dialog closes when its track or its document is gone", async () => {
  await open();
  act(() => {
    external({ project: { ...SONG, tracks: [LEAD] }, revision: 1 }, { op: "show" });
  });
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("the news does not outlive its document", async () => {
  await open();
  await finish(made(TAPE, { scene: 1 }));
  act(() => {
    external({ document: NEXT_DOC, revision: 0 }, { op: "show" });
  });
  expect(news()).toBeNull();
});
