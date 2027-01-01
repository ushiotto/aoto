// 見つけた音を選ぶ・取り込むテストの土台: 空のオーディオトラックが 1 本の曲と、波形と取り込みに答えるアプリ役。
import type { Request } from "../types";
import type { Answer, Answering } from "./appRole";
import { clip, project, track } from "./fixtures";
import { DRUMS, soundApp } from "./soundScene";
import { summariesOf } from "./summary";

const VOICE = track({ id: 12, name: "Voice", role: "audio", devices: [], clips: [null, null] });
export const FOUND_SONG = project({ tracks: [VOICE] });

/** どの音も、名前では 174 BPM、聞こえるのは半分。 */
const HEARD: Answer = {
  sounds: {
    folders: [],
    index: { state: "ready", sounds: 3 },
    tempo: {
      path: DRUMS,
      seen: "s",
      shape: { channels: 1, sample_rate: 48_000, frames: 1 },
      named_bpm: 174,
      estimate: { state: "known", bpm: 87, half: 43.5, double: 174, first_frame: 0, steady: true },
      beside_name: "half",
    },
  },
};

/** どの音も、同じ形の波形。 */
const OUTLINED: Answer = {
  sounds: {
    folders: [],
    index: { state: "ready", sounds: 3 },
    outline: {
      path: DRUMS,
      seen: "s",
      shape: { channels: 1, sample_rate: 48_000, frames: 1 },
      points: [[-500, 500]],
    },
  },
};

export const foundApp: Answering = (request, current) => {
  if (request.op === "sound_outline") return OUTLINED;
  if (request.op === "sound_tempo") return HEARD;
  if (request.op !== "asset_import") return soundApp(request, current);
  const clips = request.into?.type === "slot" ? [clip({ id: 50 }), null] : [null, null];
  return { project: project({ tracks: [{ ...VOICE, clips: summariesOf(clips) }] }), revision: current.revision + 1 };
};

/** `op` にだけ `answer` と答える。 */
export const foundBut =
  (op: Request["op"], answer: Answer): Answering =>
  (request, current) =>
    request.op === op ? answer : foundApp(request, current);
