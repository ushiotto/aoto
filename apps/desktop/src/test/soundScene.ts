// 音を探す欄のテストの土台: フォルダと索引を持ち、足す・外す・調べる・探すを、本物と同じ答え方で行うアプリ役。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { Job, Request, SoundEntry, SoundFolder, SoundIndex, SoundReport } from "../types";
import { app, type Answer, type Answering } from "./appRole";
import { settled } from "./chainHarness";
import { press } from "./screenSteps";

export const DRUMS = "/Volumes/Sound/Drums";
export const LOOPS = "/Volumes/Sound/Loops";

export const sound = (name: string, folder = DRUMS): SoundEntry => ({
  path: `${folder}/${name}`,
  folder,
  seen: `seen ${name}`,
  bytes: 100,
  shape: { channels: 1, sample_rate: 48_000, frames: 24_000 },
});

/** アプリ役のディスク: フォルダごとの音。 */
interface Shelf {
  disk: Record<string, readonly SoundEntry[]>;
  folders: string[];
  /** 最後に調べたときのもの。まだなら null。 */
  indexed: Record<string, readonly SoundEntry[]> | null;
  version: number;
}
const START: Shelf = { disk: {}, folders: [], indexed: null, version: 0 };
let shelf: Shelf = { ...START };

export function shelfBecomes(change: Partial<Shelf>) {
  shelf = { ...START, version: shelf.version + 1, ...change };
}
/** 調べ終わっている `disk` の、すべてのフォルダを見る。 */
export const indexedShelf = (disk: Shelf["disk"]): Partial<Shelf> => ({
  disk,
  folders: Object.keys(disk),
  indexed: disk,
});

const folder = (path: string): SoundFolder => {
  const found = shelf.indexed?.[path];
  return found === undefined
    ? { path, state: "unscanned" }
    : { path, state: "scanned", found: { sounds: found.length, unusable: 0, gave_up: 0, left_out: [] } };
};
const all = () => shelf.folders.flatMap((path) => shelf.indexed?.[path] ?? []);
const report = (): SoundReport => {
  const sounds = Object.values(shelf.indexed ?? {}).reduce((sum, list) => sum + list.length, 0);
  const index: SoundIndex = shelf.indexed === null ? { state: "missing" } : { state: "ready", sounds };
  return { folders: shelf.folders.map((path) => folder(path)), index };
};

const fail = (): never => {
  throw new Error("serve() を先に呼ぶ");
};

/** 次に探した答えを、戻り値を呼ぶまで止める。 */
export function holdSearch() {
  const original = vi.mocked(api.execute).getMockImplementation() ?? fail;
  let deliver: (() => void) | undefined;
  vi.mocked(api.execute).mockImplementationOnce(async (request) => {
    const outcome = await original(request);
    await new Promise<void>((resolve) => {
      deliver = resolve;
    });
    return outcome;
  });
  return () => deliver?.();
}

/** アプリが、音のフォルダを見る仕事を知らせてきた (無ければ null)。`job` は、並んで進む仕事。 */
export function tellScan(scan: Job | null, job: Job | null = null) {
  const { scan: _, ...rest } = app.current;
  app.current = scan === null ? rest : { ...rest, scan };
  act(() => {
    vi.mocked(api.onJobChanged).mock.lastCall?.[0]({ ...(scan && { scan }), ...(job && { job }) });
  });
}

/** 探す欄に `words` と打つ。 */
export async function typeWords(words: string) {
  fireEvent.change(searchBox(), { target: { value: words } });
  await settled();
}

type Asked<Op extends Request["op"]> = Extract<Request, { op: Op }>;
const answers = {
  sound_folder_add: ({ path }: Asked<"sound_folder_add">) => {
    shelfBecomes({ ...shelf, folders: [...shelf.folders, path], version: shelf.version + 1 });
    return { sounds: report() };
  },
  sound_folder_remove: ({ path }: Asked<"sound_folder_remove">) => {
    const folders = shelf.folders.filter((one) => one !== path);
    shelfBecomes({ ...shelf, folders, version: shelf.version + 1 });
    return { sounds: report() };
  },
  sound_scan: () => {
    shelfBecomes({ ...shelf, indexed: shelf.disk, version: shelf.version + 1 });
    return { sounds: { ...report(), opened: 1 } };
  },
  sound_search: ({ words = "", limit = 100, after = `0-${String(shelf.version)}` }: Asked<"sound_search">): Answer => {
    const [from = 0, version] = after.split("-").map(Number);
    if (version !== shelf.version) return { kind: "stale", message: "the sounds changed" };
    const found = all().filter(({ path }) => path.toLowerCase().includes(words.toLowerCase()));
    const next = from + limit < found.length ? { next: `${String(from + limit)}-${String(version)}` } : {};
    const page = { sounds: found.slice(from, from + limit), matched: found.length, ...next };
    return { sounds: { ...report(), page } };
  },
};

export const soundApp: Answering = (request) => {
  if (request.op === "sound_folder_add") return answers.sound_folder_add(request);
  if (request.op === "sound_folder_remove") return answers.sound_folder_remove(request);
  if (request.op === "sound_scan") return answers.sound_scan();
  return request.op === "sound_search" ? answers.sound_search(request) : {};
};

/** 探すと `sounds` と答え、ほかには何も変えないアプリ役。 */
export const searchFinds =
  (sounds: SoundReport): Answering =>
  ({ op }) =>
    op === "sound_search" ? { sounds } : {};
/** `op` だけを断る。 */
export const refusingOnly =
  (op: Request["op"], refusal: Answer): Answering =>
  (request, view) =>
    request.op === op ? refusal : soundApp(request, view);

/** 画面が送った、音のフォルダの依頼。古い順。 */
export const soundRequests = (): Request[] =>
  vi
    .mocked(api.execute)
    .mock.calls.map(([request]) => request)
    .filter(({ op }) => op.startsWith("sound_"));

export async function openSounds() {
  await press("音を探す");
  await screen.findByRole("region", { name: "音を探す" });
  await settled();
}
export const searchBox = () => screen.getByRole("textbox", { name: "音を名前とフォルダで探す" });
/** 並んでいる音の名前 (読み終えた行)。 */
export const listed = () =>
  Array.from(
    document.querySelectorAll(".sound-row:not([aria-busy]) .sound-name > :first-child"),
    (row) => row.textContent,
  );
