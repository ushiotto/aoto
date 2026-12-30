// クリップを切り分けるテストの土台: 切れ目を答え、切り、一部を聞かせるアプリ役。音は 1 秒 (48,000 フレーム、120 BPM で 2 拍)、帯は 480 px
// なので、1 px が 100 フレーム。打音の頭は、6,000・30,000・42,000 (src/test/samplerFixture.ts)。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import { contentOf, isNoteClip } from "../logic/clips";
import type {
  AudioStatus,
  PreviewState,
  Project,
  Refusal,
  Request,
  SliceBy,
  SliceCut,
  SliceOrder,
  SliceReport,
  View,
} from "../types";
import { answering, audioBecomes, requests } from "./appHarness";
import type { Answer, Answering } from "./appRole";
import { settled } from "./chainHarness";
import { clipApp, openClip, song } from "./clipHarness";
import { audioReport, audioStatus, track } from "./fixtures";

export const HITS = [6000, 30_000, 42_000];
const FRAMES_PER_BEAT = 24_000;

/** できるドラムのトラック。 */
export const SLICED = track({ id: 95, name: "Break slices", clips: [null, null] });

function framesOf(by: SliceBy): number[] {
  if (by.type === "hits") return HITS;
  if (by.type === "at") return by.frames;
  return Array.from({ length: Math.ceil(2 / by.beats) }, (_, line) => Math.round(line * by.beats * FRAMES_PER_BEAT));
}

/** 区間の頭は、いつも切れる。 */
export function reportOf({ by, dry_run }: Pick<SliceOrder, "by" | "dry_run">, current: Project): SliceReport {
  const clip = contentOf(current, 51);
  const { start, end } = clip && !isNoteClip(clip) ? clip.audio.region : { start: 0, end: 48_000 };
  const frames = [...new Set([start, ...framesOf(by).filter((frame) => frame > start && frame < end)])];
  const cuts = frames
    .toSorted((a, b) => a - b)
    .map((frame, index): SliceCut =>
      Object.assign({ frame }, index < 64 ? { note: 36 + index } : {}, frame === start ? { fixed: true } : {}),
    );
  return { ...(dry_run === true ? {} : { track: SLICED.id }), scene: 1, start, end, cuts, doubled: true };
}

let status: AudioStatus = audioStatus();
const next = (sound: AudioStatus["preview"]["sound"]): AudioStatus => {
  status = { ...status, serial: status.serial + 1, preview: { ...status.preview, sound } };
  return status;
};

function sounded(request: Request): Answer | null {
  const { sound } = status.preview;
  if (request.op === "sound_stop") return { audio: { status: next(sound && { ...sound, state: "ended" }) } };
  if (request.op !== "clip_hear") return null;
  const turn = (sound?.turn ?? 0) + 1;
  const quiet = { peak_db: null, samples_over_0db: 0, gaps: 0 };
  return { audio: { status: next({ turn, path: "/tmp/loops.assets/a.wav", state: "reading", ...quiet }) } };
}

/** 聞いているものが、`state` になったと、アプリが知らせてきた。 */
export async function partBecomes(state: PreviewState) {
  const { sound } = status.preview;
  if (sound === null) throw new Error("まだ何も頼まれていません");
  const { turn, path, peak_db, samples_over_0db, gaps } = sound;
  act(() => {
    audioBecomes(audioReport(next({ turn, path, peak_db, samples_over_0db, gaps, ...state })));
  });
  await settled();
}

export const sliceApp =
  (undone?: Project): Answering =>
  (request, current) => {
    const heard = sounded(request);
    if (heard !== null) return heard;
    if (request.op !== "clip_slice") return clipApp(undone)(request, current);
    const sliced = reportOf(request.order, current.project);
    if (request.order.dry_run === true) return { sliced };
    const tracks = [...current.project.tracks, SLICED];
    return { sliced, revision: current.revision + 1, project: { ...current.project, tracks } };
  };

/** `which` の依頼だけに、`answer` を答える。ほかは、いつもどおり。 */
export function answeringTo(
  which: "hits" | "dry" | "cut" | "hear",
  answer: Refusal | ((current: View) => Partial<View>),
) {
  const isIt = (request: Request) => {
    if (request.op !== "clip_slice") return which === "hear" && request.op === "clip_hear";
    const { by, dry_run } = request.order;
    if (which === "hits") return by.type === "hits";
    return which === (dry_run === true ? "dry" : "cut");
  };
  answering((request, current) => {
    if (!isIt(request)) return sliceApp()(request, current);
    return typeof answer === "function" ? answer(current) : answer;
  });
}

/** 切り分ける段を開く。はじめの切れ目は、打音の頭。 */
export async function openSlices(change: Partial<View> = {}) {
  status = audioStatus();
  const user = await openClip({ project: song(), ...change });
  answering(sliceApp());
  audioBecomes(audioReport(next(null)));
  await click("スライス");
  return user;
}

export async function click(name: string) {
  fireEvent.click(screen.getByRole("button", { name }));
  await settled();
}
export async function every(beats: string) {
  fireEvent.change(screen.getByRole("combobox", { name: "拍ごとに切る間隔" }), { target: { value: beats } });
  await settled();
}
export function strip() {
  const found = screen.getByRole("listbox", { name: "切れ目" });
  vi.spyOn(found, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 480, 16));
  return found;
}
export async function pressAt(x: number, more: object = {}) {
  fireEvent.pointerDown(strip(), { clientX: x, button: 0, pointerId: 1, ...more });
  fireEvent.pointerUp(strip(), { clientX: x, button: 0, pointerId: 1, ...more });
  await settled();
}
export async function key(name: string, more: object = {}) {
  strip().focus();
  fireEvent.keyDown(strip(), { key: name, ...more });
  await settled();
}

/** 帯の線の場所 (フレーム)。 */
export const lines = () =>
  [".slice-fixed", ".marker-flags"]
    .flatMap((name) => {
      const path = document.querySelector(`.marker-strip ${name}`)?.getAttribute("d") ?? "";
      return Array.from(path.matchAll(/M([\d.]+) /gu), ([, x]) => Math.round(Number(x) * 48));
    })
    .toSorted((a, b) => a - b);
/** 切り分けの依頼の頼み方。`dry` は、尋ねただけのもの。 */
export const slicesSent = () =>
  requests().flatMap((request) =>
    request.op === "clip_slice" ? [{ by: request.order.by, dry: request.order.dry_run === true }] : [],
  );
/** 聞いたところと、止めたこと。 */
export const partsHeard = () =>
  requests().flatMap((request) => {
    if (request.op === "sound_stop") return ["stop"];
    return request.op === "clip_hear" ? [`${request.over ? "over " : ""}${request.start}-${request.end}`] : [];
  });
export const said = () => document.querySelector(".slice-bar [role=alert]")?.textContent ?? null;
export const reading = () => document.querySelector(".slice-bar output.fit")?.textContent;
export const cutButton = () => screen.getByRole<HTMLButtonElement>("button", { name: "切り分ける" });
