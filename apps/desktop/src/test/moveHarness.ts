// クリップを運ぶ画面のテストの土台: 移す・写す・複製するを、本物と同じ前提と断り方で中身に当てるアプリ役と、スロットの上のポインター。
import { knownClips } from "../logic/clips";
import { act, fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { Clip, ClipRef, Command, Project, Request, View } from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { down, settled } from "./chainHarness";
import { audioClip, BREAK, loops } from "./clipFixtures";
import { bus, clip, project, track, view } from "./fixtures";
import { slots, summaryOf, wholeOf } from "./summary";

export const RIFF = clip({ name: "Riff" });
/** Bass (10): Riff (50) と空。Drums (11): 空と Beat (52)。Loops (90): Break (51) と空。リターン (20)。 */
export const song = (bass: (Clip | null)[] = [RIFF, null], drums: (Clip | null)[] = [null, BEAT]): Project =>
  project({
    tracks: [
      track({ clips: bass }),
      track({ id: 11, name: "Drums", clips: drums }),
      loops([audioClip({ id: 51 }), null]),
      bus("return"),
    ],
    assets: [BREAK],
  });
const BEAT = clip({ id: 52, name: "Beat" });

const idOf = (ref: ClipRef): number => {
  if (typeof ref === "number") return -1;
  return "clip" in ref ? ref.clip : ref.id;
};
const put = (current: Project, id: number, row: number, made: Clip | null): Project => ({
  ...current,
  tracks: current.tracks.map((one) =>
    one.id === id ? { ...one, clips: slots(knownClips(one).with(row, made && summaryOf(made))) } : one,
  ),
});

/** クリップを動かす Command を中身に当てる。置けなければ null。 */
function carried(current: Project, command: Command): Project | null {
  if (command.type !== "clip_move" && command.type !== "clip_copy" && command.type !== "clip_duplicate") return current;
  const from = current.tracks.find((one) => one.id === idOf(command.track));
  if (!from) return null;
  const clips = knownClips(from);
  const row = clips.findIndex((one) => one?.id === idOf(command.scene));
  const source = wholeOf(clips[row]);
  if (!source) return null;
  const to =
    command.type === "clip_duplicate"
      ? { track: from.id, row: clips.findIndex((one, index) => index > row && one === null) }
      : { track: idOf(command.to_track), row: current.scenes.findIndex(({ id }) => id === idOf(command.to_scene)) };
  const target = current.tracks.find((one) => one.id === to.track);
  if (!target || knownClips(target)[to.row] !== null || (target.role === "audio") !== (from.role === "audio"))
    return null;
  if (command.type === "clip_move") return put(put(current, from.id, row, null), to.track, to.row, source);
  return put(current, to.track, to.row, { ...source, id: 200 });
}

const moveApp =
  (undone: Project) =>
  (request: Request, current: View): Partial<View> | { kind: "stale" | "rejected"; message: string } => {
    if (!("expected_revision" in request) || request.expected_revision !== current.revision)
      return { kind: "stale", message: `revision is ${current.revision}` };
    if (request.op !== "dispatch") return {};
    const next = request.command.type === "undo" ? undone : carried(current.project, request.command);
    return next === null
      ? { kind: "rejected", message: "track 2 already has a clip" }
      : { project: next, revision: current.revision + 1 };
  };

/** セッションを開いた画面。Undo は、始まりの中身に戻す。 */
export async function openSession(initial = song()) {
  serve(view({ project: initial }));
  answering(moveApp(initial));
  const user = await renderApp();
  vi.mocked(api.execute).mockClear();
  return user;
}

export const slot = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}( |$)`, "u") });
/** そのスロットに付いている印。 */
export const marks = (name: string) =>
  ["lifted", "landing", "refused", "carrying", "copying", "nowhere"].filter((mark) =>
    slot(name).classList.contains(mark),
  );
export const said = () => within(screen.getByRole("main")).getByRole("status").textContent;

const at = { button: 0, pointerId: 5 };
/** ポインターの下を、`under` にする (jsdom は配置を持たない)。 */
export const point = (under: Element | null) => {
  Object.defineProperty(document, "elementFromPoint", { configurable: true, value: () => under });
};
/** `grabbed` を掴んだまま、`under` の上へ動かす。 */
export function over(grabbed: Element, under: Element | null, keys: object = {}) {
  point(under);
  fireEvent.pointerMove(grabbed, { ...at, clientX: 60, clientY: 60, ...keys });
}
/** 離す。ブラウザは、掴んでいた要素に `click` も届ける。 */
export function release(grabbed: Element, keys: object = {}) {
  fireEvent.pointerUp(grabbed, { ...at, clientX: 60, clientY: 60, ...keys });
  if (grabbed.isConnected) fireEvent.click(grabbed, { detail: 1, ...keys });
}
/** Riff を掴んで、`name` の上まで運んだところ。 */
export function carry(name: string, keys: object = {}) {
  const grabbed = slot("Bass シーン1");
  down(grabbed, 10, 10);
  over(grabbed, slot(name), keys);
  return grabbed;
}

/** 画面の外 (CLI) で、中身が替わった。 */
export function changed(revision: number, change: Partial<View>) {
  act(() => {
    external({ revision, ...change }, { op: "show" });
  });
}

/** 送った Command。答えが画面に出そろうまで待つ。 */
export async function commandsSent() {
  await settled();
  return requests().flatMap((request) => (request.op === "dispatch" ? [request.command] : []));
}
