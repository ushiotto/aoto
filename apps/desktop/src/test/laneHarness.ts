// エンベロープの欄のテストの土台: 点の依頼を、本物と同じ前提の確かめ方と決まり (同じ拍に 2 つ置かない、並べ直す) で当てるアプリ役。
import { act, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import { laneKey, pointsAt } from "../logic/lane";
import type { LaneTarget } from "../logic/laneScale";
import type { Command, Envelope, EnvelopePoint, Project, Request, View } from "../types";
import { answering, external, renderApp, serve } from "./appHarness";
import { chainApp, down, move, settled, up } from "./chainHarness";
import { view } from "./fixtures";
import { at, CUTOFF, drawn } from "./laneFixtures";

export const POINTS = [at(0, 200), at(1, 800), at(2, 400, "hold")];
export const SONG = drawn([{ target: CUTOFF, points: POINTS }]);

const inOrder = (points: EnvelopePoint[]) => points.toSorted((a, b) => a.beat - b.beat);

/** `points` に、依頼を当てたもの。通らないなら null。 */
function drawnBy(points: EnvelopePoint[], command: Command): EnvelopePoint[] | null {
  if (command.type === "envelope_set") return command.points;
  if (command.type === "envelope_set_point")
    return inOrder([...points.filter(({ beat }) => beat !== command.point.beat), command.point]);
  if (command.type === "envelope_remove_point") return points.toSpliced(command.point - 1, 1);
  if (command.type !== "envelope_move_point") return [];
  const rest = points.toSpliced(command.point - 1, 1);
  const own = points[command.point - 1];
  if (own === undefined || rest.some(({ beat }) => beat === command.beat)) return null;
  return inOrder([...rest, { ...own, beat: command.beat, value: command.value }]);
}

function applied(current: Project, command: Command, target: LaneTarget): Project | null {
  const clip = current.tracks[0]?.clips[0];
  const points = drawnBy([...pointsAt(clip, laneKey(target))], command);
  if (!clip || points === null) return null;
  const others = (clip.envelopes ?? []).filter((one) => laneKey(one.target) !== laneKey(target));
  const envelopes: Envelope[] = points.length === 0 ? others : [...others, { target, points }];
  const tracks = current.tracks.map((one) => ({
    ...one,
    clips: one.clips.map((slot) => (slot?.id === clip.id ? { ...clip, envelopes } : slot)),
  }));
  return { ...current, tracks };
}

/** 開いている先 `target` の点の依頼を、中身に当てるアプリ役。Undo は、`undone` に戻す。 */
const laneApp = (target: LaneTarget, undone: Project) => (request: Request, current: View) => {
  const answer = chainApp(request, current);
  if (!("kind" in answer) && request.op === "dispatch" && request.command.type === "undo")
    return { ...answer, project: undone };
  if ("kind" in answer || request.op !== "dispatch" || !request.command.type.startsWith("envelope_")) return answer;
  if (request.command.type === "envelope_resume") return answer;
  const next = applied(current.project, request.command, target);
  return next === null
    ? { kind: "rejected" as const, message: "a point is already there" }
    : { ...answer, project: next };
};

export const plot = () => screen.getByRole("listbox", { name: "エンベロープの点" });
export const lane = () => within(screen.getByRole("region", { name: /のエンベロープ$/u }));
export const picker = () => screen.getByRole("combobox", { name: "エンベロープ" });
/** 欄の読み (選んでいる点か、点の数)。 */
export const reading = () => lane().getByRole("status").textContent;

/** 先 `target` の線を開いた画面。絵は 400 × 80 px (1 拍 = 100 px)。 */
export async function openLane(project: Project = SONG, target: LaneTarget = CUTOFF, change: Partial<View> = {}) {
  serve(view({ project, ...change }));
  answering(laneApp(target, project));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: /^Bass シーン1 /u }));
  await user.selectOptions(picker(), laneKey(target));
  await settled();
  vi.spyOn(plot(), "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 400, 80));
  vi.mocked(api.execute).mockClear();
  return user;
}

/** 押して、`to` まで動かして (`more` は ⇧ など)、離す。 */
export async function drag(from: readonly [number, number], to: readonly [number, number], more: object = {}) {
  down(plot(), ...from, more);
  move(plot(), ...to, more);
  up(plot(), ...to);
  await settled();
}

/** これからの Undo が、中身を `undone` に戻すようにする。 */
export function undoingTo(undone: Project, target: LaneTarget = CUTOFF) {
  answering(laneApp(target, undone));
}

/** 画面の外で、中身が替わった (CLI の変更)。 */
export function changed(project: Project, revision: number) {
  act(() => {
    external({ project, revision }, { op: "show" });
  });
}
