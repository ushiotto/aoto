// プリセットの欄のテストの土台: ライブラリの見本と、当てる・保存する・名前を変える・消すを、本物と同じ答え方で行うアプリ役。
import { fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { Device, Job, PresetEntry, PresetMisfit, PresetReport, Refusal, Request, View } from "../types";
import { answering, renderApp, serve } from "./appHarness";
import { app, forWindow, type Answering } from "./appRole";
import { CHAIN, chainApp, settled } from "./chainHarness";
import { bus, project, track, view } from "./fixtures";
import { present } from "./present";
import { button, press } from "./screenSteps";

/** アプリの断りの文 (crates/aoto-app/src/presets.rs の `Misfit`)。 */
export const ONLY_TRACK = "it has an instrument, and only an instrument track has a place for one";
export const WHOLE_CHAIN = "a chain preset replaces the whole chain";
export const OTHER_PART = "it goes to another part of the chain";

const NOT_ON_BUSSES: PresetMisfit = { hosts: ["audio", "return", "group", "master"], parts: [], reason: ONLY_TRACK };
const WHOLE: PresetMisfit = { hosts: [], parts: ["notes", "instrument", "audio"], reason: WHOLE_CHAIN };

/** 自分のプリセットのしるし (アプリが並べるもの)。 */
export const WARM = "warm-1";
export const BASS = "bass-1";

export const preset = (change: Partial<PresetEntry> = {}): PresetEntry => ({
  name: "Warm",
  seen: WARM,
  state: "ready",
  chain: false,
  devices: ["filter"],
  misfits: [{ hosts: [], parts: ["notes", "instrument"], reason: OTHER_PART }],
  ...change,
});
export const chainPreset = (change: Partial<PresetEntry> = {}): PresetEntry =>
  preset({
    name: "Bass",
    seen: BASS,
    chain: true,
    devices: ["instrument", "drive"],
    misfits: [NOT_ON_BUSSES, WHOLE],
    ...change,
  });

/** aoto に入っているもの: 消すことも置き換えることもできないので、しるしがない。 */
function factory(own: PresetEntry): PresetEntry {
  const { seen: _, ...entry } = own;
  return entry;
}

export const ENTRIES: readonly PresetEntry[] = [
  factory(chainPreset({ name: "factory:Acid" })),
  factory(preset({ name: "factory:Dark" })),
  chainPreset(),
  factory(preset({ name: "Broken", state: "unreadable", devices: [], misfits: [], problem: "it is not a preset" })),
  factory(preset({ name: "Future", state: "newer", devices: [], misfits: [], problem: "written by a newer aoto" })),
  preset(),
];

const FOLDER = "/Users/me/Music/aoto";
/** ライブラリの中身を替える (画面には知らせない)。 */
export function libraryBecomes(presets: readonly PresetEntry[] | Refusal, omitted?: number) {
  app.library =
    "kind" in presets
      ? presets
      : { folder: FOLDER, presets: [...presets], ...(omitted === undefined ? {} : { omitted }) };
}
/** 別のファイルになる (保存し直した、など) たびに、新しいしるしになる。 */
let written = 0;
const freshly = (name: string): PresetEntry => {
  written += 1;
  return preset({ name, seen: `written-${written}` });
};
const listed = (): PresetEntry[] => ("kind" in app.library ? [] : (app.library.presets ?? []));

let nextId = 3000;
/** Undo で戻る状態。 */
let history: View["project"][] = [];

/** 当てたあとの並び: 入れ替えたものだけ (チェーンなら、音源のほかすべて) が、新しい ID になる。 */
const loaded = (devices: readonly Device[], replaces: number | null): Device[] =>
  devices.map((device) => {
    if (replaces === null ? device.kind === "instrument" : device.id !== replaces) return device;
    nextId += 1;
    return { ...device, id: nextId };
  });

function applied(request: Extract<Request, { op: "preset_load" }>, current: View): Partial<View> {
  const { track: at, replaces } = request;
  const target = typeof at === "object" ? at.id : null;
  const id = typeof replaces === "object" ? replaces.id : null;
  history = [...history, current.project];
  return {
    revision: current.revision + 1,
    project: {
      ...current.project,
      tracks: current.project.tracks.map((one) =>
        one.id === target ? { ...one, devices: loaded(one.devices, id) } : one,
      ),
    },
    presets: { folder: FOLDER, done: { did: "loaded", name: request.name, key_left_out: false } },
  };
}

/** ライブラリを変えて、したことを答える。 */
function shelved(presets: readonly PresetEntry[], done: NonNullable<PresetReport["done"]>): Partial<View> {
  libraryBecomes(presets);
  return { presets: { folder: FOLDER, done } };
}

/** `name` が、もう `seen` のものではないときの、アプリの断り。 */
const strayed = (name: string, seen: string): Refusal | null =>
  listed().find((entry) => entry.name === name)?.seen === seen
    ? null
    : { kind: "rejected", message: `the preset "${name}" is not the one that was listed` };

/** プリセットの依頼に、本物と同じく答える。ほかは、チェーンのアプリ役。 */
export const presetApp: Answering = (request, current) => {
  // oxlint-disable-next-line typescript/switch-exhaustiveness-check -- ほかの依頼は、どれもチェーンのアプリ役が答える
  switch (request.op) {
    case "preset_load":
      return applied(request, current);
    case "preset_save": {
      const { name } = request;
      const others = listed().filter((entry) => entry.name !== name);
      if (request.overwrite !== undefined) {
        const why = strayed(name, request.overwrite);
        if (why !== null) return why;
      } else if (others.length < listed().length)
        return { kind: "rejected", message: `there is already a preset named "${name}"` };
      return shelved([...others, freshly(name)], { did: "saved", name, key_left_out: false });
    }
    case "preset_rename": {
      const { from, to } = request;
      return (
        strayed(from, request.seen) ??
        shelved(
          listed().map((entry) => (entry.name === from ? preset({ ...entry, name: to }) : entry)),
          { did: "renamed", from, to },
        )
      );
    }
    case "preset_delete":
      return (
        strayed(request.name, request.seen) ??
        shelved(
          listed().filter(({ name }) => name !== request.name),
          { did: "deleted", name: request.name },
        )
      );
    case "library_set":
      return { presets: { folder: request.folder ?? FOLDER, done: { did: "folder_set" } } };
    case "dispatch": {
      const before = history.at(-1);
      if (request.command.type !== "undo" || before === undefined) return chainApp(request, current);
      history = history.slice(0, -1);
      return { project: before, revision: current.revision + 1 };
    }
    default:
      return chainApp(request, current);
  }
};

/** Bass (音源のあるトラック) と、リターン。 */
export const SONG = project({
  tracks: [track({ devices: [...CHAIN] }), bus("return", { id: 20, name: "Room", devices: CHAIN.slice(3, 4) })],
});

export async function openLibrary(entries: readonly PresetEntry[] | Refusal = ENTRIES, song = SONG) {
  history = [];
  serve(view({ project: song }));
  libraryBecomes(entries);
  answering(presetApp);
  const user = await renderApp();
  return user;
}

export const panel = () => within(screen.getByRole("region", { name: "プリセット" }));
export const search = () => panel().getByRole("textbox", { name: "プリセットを名前で探す" });
/** `named` の行。 */
export const rowOf = (named: string) => present(document.querySelector(`[data-preset="${named}"]`));
/** 出ている行の名前。 */
export const names = () =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-preset]"), (row) => row.dataset["preset"]);

export async function openChainPresets(name = "Bass") {
  await press(`${name} のデバイスチェーン`);
  await press(`${name} のチェーンのプリセット`);
  await settled();
}

/** Bass の 4 番め (フィルター) のプリセット。 */
export async function openFilterPresets() {
  await press("Bass のデバイスチェーン");
  await press("Bass 4 Filter");
  await press("Bass 4 Filter のプリセット");
  await settled();
}

export async function click(name: string) {
  fireEvent.click(await button(name), { detail: 1 });
  await settled();
}

/** 名前の欄に打って、確定する。 */
export async function enterName(label: string, text: string) {
  const field = panel().getByRole("textbox", { name: label });
  fireEvent.change(field, { target: { value: text } });
  fireEvent.keyDown(field, { key: "Enter" });
  await settled();
}

const sent = () => vi.mocked(api.execute).mock.calls.map(([request]) => request);
export const listReads = () => sent().filter(({ op }) => op === "preset_list").length;

/** 送ったプリセットの依頼 (一覧の読みは除く)。 */
export const shelfRequests = () => sent().filter(({ op }) => op !== "preset_list" && /^(?:preset|library)_/u.test(op));

type Load = Extract<Request, { op: "preset_load" }>;
const isLoad = (request: Request): request is Load => request.op === "preset_load";
/** 送った、当てる依頼。 */
export const loads = (): Load[] => shelfRequests().filter((request) => isLoad(request));

/** 仕事の名前と、始まったばかりの姿。 */
export const jobOf = (kind: Job["kind"]): Job => ({
  id: "00000000000000b1.3",
  kind,
  state: "running",
  done_bytes: 0,
});

/** `slow` を当てるのだけが、時間のかかる仕事になる。 */
export const slowly =
  (slow: string, job: Job): Answering =>
  (request, current) =>
    isLoad(request) && request.name === slow ? { started: job.id, job } : presetApp(request, current);

/** 一覧の読みが、時間のかかる仕事になる。 */
export function listSlowly(job: Job) {
  const original = present(vi.mocked(api.execute).getMockImplementation());
  vi.mocked(api.execute).mockImplementation((request) =>
    request.op === "preset_list"
      ? Promise.resolve({ ok: true, view: forWindow({ ...app.current, started: job.id, job }) })
      : original(request),
  );
}
