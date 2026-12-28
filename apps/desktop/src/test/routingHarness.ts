// 音の行き先の画面のテストの土台: リターン・グループ・センドの Command を、本物と同じ前提の確かめ方で中身に当てるアプリ役。
import { screen, within } from "@testing-library/react";
import { insideOf } from "../logic/routing";
import type { Command, Project, Request, TrackSend, View, Track } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { bus, project, track, view } from "./fixtures";

export const send = (to: number, level_db = 0, pre = false): TrackSend => ({ to, level_db, pre });

/** Bass (Drums の中。Room へ送る)、Lead、Room、Hall、Drums (Mix の中)、Mix。 */
export const ROUTED = project({
  tracks: [
    track({ output: 30, sends: [send(20, -6)] }),
    track({ id: 11, name: "Lead" }),
    bus("return", { id: 20, name: "Room" }),
    bus("return", { id: 21, name: "Hall" }),
    bus("group", { id: 30, name: "Drums", output: 31 }),
    bus("group", { id: 31, name: "Mix" }),
  ],
});

const idOf = (target: "master" | number | { id: number }) => (typeof target === "object" ? target.id : -1);

/** `one` の一部を `change` にしたもの。 */
const replaced = (one: Track, change: Partial<Track>): Track => ({ ...one, ...change });
/** `id` のトラックの一部を `change` にしたもの。 */
export const changing = (song: Project, id: number, change: Partial<Track>): Project => ({
  ...song,
  tracks: song.tracks.map((one) => (one.id === id ? replaced(one, change) : one)),
});

/** グループの中身 (入れ子も) の ID。 */
const flowIds = (song: Project, group: number): number[] =>
  insideOf(song.tracks, group).map(({ track: one }) => one.id);

function apply(song: Project, command: Command): Project {
  if (command.type === "return_add" || command.type === "group_add") {
    const role = command.type === "return_add" ? "return" : "group";
    return { ...song, tracks: [...song.tracks, bus(role, { id: 40, name: command.name })] };
  }
  // 曲へ戻す (arrange_return) は、つなぎ方を変えない。
  if (!("track" in command) || command.type === "arrange_return") return song;
  if (command.type === "track_remove") {
    const gone = new Set([idOf(command.track), ...flowIds(song, idOf(command.track))]);
    const left = song.tracks.filter(({ id }) => !gone.has(id));
    return {
      ...song,
      tracks: left.map((one) => replaced(one, { sends: one.sends.filter(({ to }) => !gone.has(to)) })),
    };
  }
  const change = (sends: TrackSend[]): TrackSend[] => {
    if (command.type === "send_set") {
      // アプリは 32-bit float で持つ。
      const level_db = Math.fround(command.level_db);
      const to = idOf(command.to);
      return sends.some((one) => one.to === to)
        ? sends.map((one) => (one.to === to ? { ...one, level_db } : one))
        : [...sends, send(to, level_db)];
    }
    if (command.type === "send_remove") return sends.filter((one) => one.to !== idOf(command.to));
    if (command.type === "send_set_pre")
      return sends.map((one) => (one.to === idOf(command.to) ? { ...one, pre: command.pre } : one));
    return sends;
  };
  const tracks = song.tracks.map((one) => {
    if (one.id !== idOf(command.track)) return one;
    if (command.type === "track_set_output")
      return { ...one, output: command.group === null ? null : idOf(command.group) };
    return { ...one, sends: change(one.sends) };
  });
  return { ...song, tracks };
}

/** 依頼を中身に当てるアプリ役。前提が違えば、`stale` で断る。Undo は、1 つ前の中身に戻す。 */
function routingApp() {
  const history: Project[] = [];
  return (request: Request, current: View) => {
    if (!("expected_revision" in request) || request.expected_revision !== current.revision)
      return { kind: "stale" as const, message: `revision is ${current.revision}` };
    if (request.op !== "dispatch") return {};
    const revision = current.revision + 1;
    if (request.command.type === "undo") return { project: history.pop() ?? current.project, revision };
    history.push(current.project);
    return { project: apply(current.project, request.command), revision };
  };
}

export function openSession(change: Partial<View> = {}) {
  serve(view({ project: ROUTED, ...change }));
  answering(routingApp());
  return renderApp();
}

/** `name` の見出しの下の、行き先の行。 */
export const route = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name} の行き先:`, "u") });

/** `name` のトラックの、行き先の面を開いた画面。 */
export async function openRouting(name = "Bass", change: Partial<View> = {}) {
  const user = await openSession(change);
  await user.click(route(name));
  return user;
}

export const face = () => within(screen.getByRole("region", { name: "行き先" }));
export const level = (name: string) => face().getByRole("slider", { name });
