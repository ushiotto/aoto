// − / ＋ で動かす値 (メトロノーム、マスター) を、本物と同じ前提の確かめ方と範囲で、中身に当てるアプリ役。
import type { Command, Project, Request, View } from "../types";

const metronome = (song: Project, change: Partial<Project["transport"]["metronome"]>): Project => ({
  ...song,
  transport: { ...song.transport, metronome: { ...song.transport.metronome, ...change } },
});

/** Command を当てた中身。範囲の外なら、断る理由。 */
function apply(song: Project, command: Command): Project | string {
  if (command.type === "count_in_set")
    return command.bars > 4 ? "the count-in is at most 4 bars" : metronome(song, { count_in_bars: command.bars });
  if (command.type === "metronome_set_level")
    return command.db < -60 || command.db > 6
      ? "the metronome level must be between -60 and 6 dB"
      : metronome(song, { level_db: command.db });
  if (command.type === "master_set_volume") return { ...song, master: { volume_db: command.volume_db, devices: [] } };
  return song;
}

/** 依頼に付いた合言葉。古い順 (付いていなければ undefined)。 */
export const gesturesOf = (requests: readonly Request[]) =>
  requests.map((request) => ("gesture" in request ? request.gesture : undefined));

/** 依頼への答え (src/test/appHarness.tsx の `answering` に渡す)。前提が違えば `stale` で断る。 */
export function stepApp(request: Request, current: View) {
  if (!("expected_revision" in request) || request.expected_revision !== current.revision)
    return { kind: "stale" as const, message: `revision is ${current.revision}` };
  if (request.op !== "dispatch") return {};
  const project = apply(current.project, request.command);
  if (typeof project === "string") return { kind: "rejected" as const, message: project };
  return { project, revision: current.revision + 1 };
}
