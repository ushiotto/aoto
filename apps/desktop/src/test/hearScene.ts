// 見つけた音を聞くテストの土台: 鳴らす・止める・大きさに、本物と同じ状態で答えるアプリ役。
import { act, fireEvent, screen } from "@testing-library/react";
import type { AudioStatus, Meter, Preview, PreviewMeter, PreviewState, PreviewTempo, Refusal, Request } from "../types";
import { answering, audioBecomes, requests, tellMeters } from "./appHarness";
import type { Answer, Answering } from "./appRole";
import { settled } from "./chainHarness";
import { audioLost, audioReport, audioStatus } from "./fixtures";
import { foundApp } from "./foundScene";
import { recordingBecomes } from "./recordingHarness";
import { recording } from "./recordingScene";
import { DRUMS, indexedShelf, openSounds, shelfBecomes, sound } from "./soundScene";

export const pathOf = (name: string) => `${DRUMS}/${name}.wav`;

const START: Preview = { settings: { level_db: -12, on_choosing: false }, sound: null };
let status: AudioStatus = audioStatus();

const next = (change: Partial<Preview>): AudioStatus => {
  status = { ...status, serial: status.serial + 1, preview: { ...status.preview, ...change } };
  return status;
};

/** 最後に頼まれた音が、`state` になったと、アプリが知らせてきた。 */
export async function soundBecomes(state: PreviewState, peak: number | null = null, tempo?: PreviewTempo) {
  const { sound: last } = status.preview;
  if (last === null) throw new Error("まだ何も頼まれていません");
  const { turn, path } = last;
  const heard = { turn, path, samples_over_0db: 0, gaps: 0, peak_db: peak, ...(tempo && { tempo }), ...state };
  act(() => {
    audioBecomes(audioReport(next({ sound: heard })));
  });
  await settled();
}

const played = (path: string): Partial<Preview> => ({
  sound: {
    turn: (status.preview.sound?.turn ?? 0) + 1,
    path,
    state: "reading",
    peak_db: null,
    samples_over_0db: 0,
    gaps: 0,
  },
});
const stopped = (): Partial<Preview> => {
  const { sound: last } = status.preview;
  if (last?.state !== "reading" && last?.state !== "waiting" && last?.state !== "playing") return {};
  return { sound: { ...last, state: "ended" } };
};

function changed(request: Request): Partial<Preview> | null {
  if (request.op === "sound_play") return played(request.path);
  if (request.op === "sound_stop") return stopped();
  if (request.op !== "sound_play_set") return null;
  const { settings } = status.preview;
  const { level_db: level = settings.level_db, on_choosing: choosing = settings.on_choosing } = request;
  const { follow_tempo: follows = settings.follow_tempo === true } = request;
  return { settings: { level_db: level, on_choosing: choosing, ...(follows && { follow_tempo: true }) } };
}

const answer = (request: Request): Answer | null => {
  const change = changed(request);
  return change === null ? null : { audio: { status: next(change) } };
};
export const hearingApp: Answering = (request, current) => answer(request) ?? foundApp(request, current);

/** 音が 3 つ並ぶ欄を開く。`settings` は、試し聞きの設定。 */
export async function openHearing(settings: Partial<Preview["settings"]> = {}) {
  status = audioStatus({ preview: { ...START, settings: { ...START.settings, ...settings } } });
  audioBecomes(audioReport(next({})));
  shelfBecomes(indexedShelf({ [DRUMS]: ["Kick", "Snare", "Tom"].map((name) => sound(`${name}.wav`)) }));
  answering(hearingApp);
  await openSounds();
}
export async function choose(name: RegExp) {
  fireEvent.click(screen.getByRole("option", { name }));
  await settled();
}
export const list = () => screen.getByRole("listbox", { name: "見つけた音" });

/** 画面が送った、試し聞きの依頼。鳴らすものは、名前で書く。 */
export const heard = () =>
  requests().flatMap((request): (string | { level: number | undefined; choosing: boolean | undefined })[] => {
    if (request.op === "sound_stop") return ["stop"];
    if (request.op === "sound_play_set") return [{ level: request.level_db, choosing: request.on_choosing }];
    if (request.op !== "sound_play") return [];
    return [`${request.over ? "over " : ""}${request.path.slice(DRUMS.length + 1, -4)}`];
  });

/** 鳴らすことだけを断る。 */
export function refusePlaying(refusal: Refusal) {
  answering((request, current) => (request.op === "sound_play" ? refusal : hearingApp(request, current)));
}
/** 出力のデバイスがいなくなった。 */
export async function loseOutput() {
  act(() => {
    audioBecomes(audioReport(audioLost(50)));
  });
  await settled();
}
export function startRecording() {
  act(() => {
    recordingBecomes({ recording: recording() });
  });
}

const SILENT: Meter = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 };
/** 試し聞きのメーターが届いた。 */
export const tellPreview = (preview: PreviewMeter) =>
  tellMeters({ tracks: [], master: SILENT, reductions: [], preview });
