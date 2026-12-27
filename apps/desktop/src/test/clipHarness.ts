// オーディオクリップの画面のテストの土台: クリップの依頼を、本物と同じ前提の確かめ方で中身に当てるアプリ役。
import { act, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import { isNoteClip, soundClipIn, type SoundClip } from "../logic/clips";
import { markerMap } from "../logic/warp";
import type {
  Asset,
  AudioClip,
  Clip,
  Command,
  Project,
  Request,
  SampleState,
  SampleStatus,
  View,
  Warp,
} from "../types";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { chainApp, settled } from "./chainHarness";
import { audioClip, BREAK, loops } from "./clipFixtures";
import { project, view } from "./fixtures";

export const COPY: Asset = { ...BREAK, id: 71, source: { ...BREAK.source, name: "copy.wav" } };
export const PAD: Asset = {
  id: 72,
  source: { ...BREAK.source, name: "pad.wav", content: { bytes: 9, sha256: "pad" } },
};

const loaded = ({ id }: Asset, state: SampleStatus = "ready"): SampleState => ({
  asset: id,
  state,
  bytes: 2048,
  broken_samples: 0,
});
export const states = (state: SampleStatus = "ready") => [BREAK, COPY, PAD].map((asset) => loaded(asset, state));

/** 1 秒の音が 2 拍 (120 BPM)。頭・真ん中・終わりに、マーカー。 */
export const warped = (enabled = true): Warp => ({
  enabled,
  mode: "beats",
  markers: [
    { frame: 0, beat: 0 },
    { frame: 24_000, beat: 1 },
    { frame: 48_000, beat: 2 },
  ],
});

/** Loops の 1 行めがクリップ (ID 51)、2 行めが空のプロジェクト。 */
export const song = (change: Partial<AudioClip> = {}, first: Clip | null = audioClip({ id: 51 })): Project =>
  project({
    tracks: [loops([first && !isNoteClip(first) ? { ...first, audio: { ...first.audio, ...change } } : first, null])],
    assets: [BREAK, COPY, PAD],
  });

const inClips = (current: Project, change: (clip: Clip | null, index: number) => Clip | null): Project => ({
  ...current,
  tracks: current.tracks.map((one) => ({ ...one, clips: one.clips.map((clip, index) => change(clip, index)) })),
});
const inSound = (current: Project, id: number, change: Partial<SoundClip["audio"]>) =>
  inClips(current, (clip) =>
    clip?.id === id && !isNoteClip(clip) ? { ...clip, audio: { ...clip.audio, ...change } } : clip,
  );

/** 音の設定を変える Command の、変わるところ。ほかの Command なら null。 */
function soundChange(command: Command): Partial<AudioClip> | null {
  if (command.type === "clip_set_region") return { region: { start: command.start, end: command.end } };
  if (command.type === "clip_set_loop") return { loop_span: { start: command.start, end: command.end } };
  if (command.type === "clip_set_start") return { start: command.frame };
  if (command.type === "clip_set_loop_enabled") return { looping: command.enabled };
  if (command.type === "clip_set_warp_bars" || command.type === "clip_set_warp_tempo") return { warp: warped() };
  return command.type === "clip_set_sound" ? { [command.param]: Math.fround(command.value) } : null;
}

/** ワープの設定を変える Command の、変わったあと。ほかの Command なら null。 */
function warpChange(warp: Warp, command: Command): Warp | null {
  const { markers } = warp;
  if (command.type === "clip_set_warp") return { ...warp, enabled: command.enabled };
  if (command.type === "clip_scale_warp") {
    const by = command.by === "double" ? 2 : 1 / 2;
    return { ...warp, markers: markers.map(({ frame, beat }) => ({ frame, beat: beat * by })) };
  }
  if (command.type === "warp_marker_remove") return { ...warp, markers: markers.toSpliced(command.marker - 1, 1) };
  if (command.type === "warp_marker_move") {
    const { frame, beat } = command;
    return { ...warp, markers: markers.with(command.marker - 1, { frame, beat }) };
  }
  if (command.type !== "warp_marker_add") return null;
  const { frame, beat } = command;
  const added = { frame, beat: beat ?? markerMap(markers)?.beatAt(frame) ?? 0 };
  return { ...warp, markers: [...markers, added].toSorted((a, b) => a.frame - b.frame) };
}

function apply(current: Project, command: Command): Project {
  const scene = "scene" in command && typeof command.scene !== "number" ? command.scene : null;
  const id = scene !== null && "clip" in scene ? scene.clip : -1;
  const change = soundChange(command);
  if (change !== null) return inSound(current, id, change);
  const own = soundClipIn(current, id)?.clip.audio.warp;
  const warp = own ? warpChange(own, command) : null;
  if (warp !== null) return inSound(current, id, { warp });
  if (command.type === "clip_clear") return inClips(current, (clip) => (clip?.id === id ? null : clip));
  if (command.type !== "clip_set_audio") return current;
  const row = current.scenes.findIndex((one) => scene !== null && "id" in scene && one.id === scene.id);
  const asset = typeof command.asset === "number" ? 0 : command.asset.id;
  return inClips(current, (clip, index) => (index === row ? audioClip({ id: 60, asset }) : clip));
}

/** 前提が違えば断り、クリップの依頼は中身に当てる。Undo は `undone` に戻す。 */
export const clipApp =
  (undone: Project = song()) =>
  (request: Request, current: View) => {
    const answer = chainApp(request, current);
    if ("kind" in answer || request.op !== "dispatch") return answer;
    const { command } = request;
    return { ...answer, project: command.type === "undo" ? undone : apply(current.project, command) };
  };

/** Loops の `row` 行めのスロット。 */
export const slot = (row: number) => screen.getByRole("button", { name: new RegExp(`^Loops シーン${row} `, "u") });

/** クリップ (ID 51) を開いた画面。`change` は、始まりの表示の変わるところ。 */
export async function openClip(change: Partial<View> = {}) {
  serve(view({ project: song(), samples: states(), ...change }));
  answering(clipApp());
  const user = await renderApp();
  await user.click(slot(1));
  await settled();
  vi.mocked(api.execute).mockClear();
  return user;
}
/** 空のスロット (2 行め) を開いた画面。 */
export async function openEmpty(change: Partial<View> = {}) {
  serve(view({ project: song(), samples: states(), ...change }));
  answering(clipApp());
  const user = await renderApp();
  await user.dblClick(slot(2));
  await settled();
  vi.mocked(api.execute).mockClear();
  return user;
}

export const face = () => within(screen.getByRole("region", { name: "Loops Break の音" }));
export const picker = () => within(screen.getByRole("region", { name: "Loops シーン2 に置く音" }));
/** 波形の上のハンドル。枠は 300 × 96 px (音は 1 秒)。 */
export function grip(name: string) {
  const handle = face().getByRole("slider", { name: `Loops Break ${name}` });
  vi.spyOn(handle.parentElement ?? handle, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 300, 96));
  return handle;
}

/** 画面の外で、中身が替わった (CLI の変更)。 */
export function changed(revision: number, change: Partial<View>) {
  act(() => {
    external({ revision, ...change }, { op: "show" });
  });
}

/** 送った Command と、そのジェスチャーの合言葉。 */
export const sentAll = () =>
  requests().flatMap((request) =>
    request.op === "dispatch" ? [{ command: request.command, gesture: request.gesture }] : [],
  );
export const commandsSent = () => sentAll().map(({ command }) => command);
