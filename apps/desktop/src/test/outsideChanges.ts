// 途中のもの (src/test/unfinishedCases.ts) のまわりで、よそから変わるもの。途中のものが付いていたもの自体は、残る。
import type { SentCommand } from "../logic/action";
import { isNoteClip } from "../logic/clips";
import { checkedRequest } from "../logic/premise";
import type { Clip, Command, Project, Request } from "../types";
import { view } from "./fixtures";

function halfRegion(clip: Clip | null): Clip | null {
  if (clip === null || isNoteClip(clip)) return clip;
  const { audio } = clip;
  return { ...clip, audio: { ...audio, region: { start: 0, end: audio.region.end / 2 } } };
}

/** 名前と、変えかた。 */
export const OUTSIDE: Readonly<Record<string, (now: Project) => Project>> = {
  "the time signature": (now) => ({
    ...now,
    transport: { ...now.transport, time_signature: { numerator: 3, denominator: 4 } },
  }),
  "the region of every audio clip": (now) => ({
    ...now,
    tracks: now.tracks.map((track) => Object.assign({}, track, { clips: track.clips.map(halfRegion) })),
  }),
};

/** 対象を ID で指しているか (画面が送るのは、これだけ)。 */
const pointsById = (command: Command): command is SentCommand =>
  !/"(?:track|scene|device|note|mapping)":\d/u.test(JSON.stringify(command));

/**
 * `requests` のうち、当てにしていたことが崩れているもの: 途中にしたときの中身 `seen` を見て作ったのに、いまの中身 `now` では、もう
 * 別の意味になる (src/logic/premise.ts)。送るときの中身とだけ比べると、打ちはじめたあとの変更に気づけない。
 */
export const unfounded = (requests: readonly Request[], seen: Project, now: Project): Command[] =>
  requests
    .flatMap((request) => (request.op === "dispatch" ? [request.command] : []))
    .filter(
      (command) =>
        !pointsById(command) || checkedRequest([command], view({ project: seen }), view({ project: now })) === null,
    );
