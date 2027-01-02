// 線のある曲と、線の点の依頼を、本物と同じ決まりで当てるアプリ役 (使うのは src/test/songLineHarness.ts)。
import { nameAt, nameOf } from "../logic/driven";
import type { LaneTarget } from "../logic/laneScale";
import { findLineHost, type LineHost } from "../logic/lineHost";
import type { Command, Device, Envelope, Project, Request, Track, View } from "../types";
import { chainApp } from "./chainHarness";
import { bus, clip, note, project, track } from "./fixtures";
import { drawnBy } from "./laneHarness";
import { lineOf, wholeLine } from "./linesSent";
import { present } from "./present";
import { summaryOf } from "./summary";

const PAN: LaneTarget = { type: "track_mix", param: "pan" };
const placed = (id: number, name: string, start: number, end: number, lines: LaneTarget[] = []) => {
  const { launch: _, ...own } = summaryOf(clip({ id, name, notes: [note({ id: id * 10 })] }));
  return { start, end, offset: 0, fade_in: 0, fade_out: 0, clip: { ...own, lines } };
};
const named = (id: number, name: string, placements: ReturnType<typeof placed>[], lines: Envelope[]): Track => {
  const { song: _, ...plain } = track({ id, name, filter: "lowpass", clips: [null, null] });
  return { ...plain, song: { at: 1, list: placements }, lines: lines.map((line) => lineOf(line)) };
};
/** マスターに `devices` を挿し、`lines` を引いた {@link lined}。 */
export const linedMaster = (lines: Envelope[] = [], devices: Device[] = []): Project => ({
  ...lined(),
  master: { volume_db: -1, devices, lines: lines.map((line) => lineOf(line)) },
});
/** 2 本のトラックとリターン。Bass には配置が 2 つ (うしろのものは、パンの線を持つ)、Lead には 1 つ。曲は 32 拍。`lines` は、Bass の線。 */
export const lined = (lines: Envelope[] = []): Project =>
  project({
    tracks: [
      named(10, "Bass", [placed(60, "Intro", 0, 8), placed(61, "Verse", 8, 16, [PAN])], lines),
      named(11, "Lead", [placed(62, "Solo", 8, 32)], []),
      { ...bus("return"), lines: [] },
    ],
  });

type LineCommand = Extract<Command, { scene: unknown; target: unknown; track: unknown }>;
const isLine = (command: Command): command is LineCommand =>
  command.type.startsWith("envelope_") && "scene" in command && command.scene === "song";

function applied(current: Project, command: LineCommand): Project | null {
  const name = nameAt(command.track, command.target);
  /** 指しているのが `own` の線なら、そこに当てたもの。通らなければ null。 */
  const drawnOn = <Own extends LineHost>(own: Own): Own | null => {
    // マスターでは、音量もパンも同じ名前になる。あるのは音量だけ。
    const target = [VOLUME, PAN, CUTOFF_OF(own)].find((one) => nameOf(own.id, one) === name);
    if (target === undefined) return own;
    const lines = own.lines ?? [];
    const old = lines.find((line) => nameOf(own.id, line.target) === name);
    const points = drawnBy([...((old && wholeLine(old)?.points) ?? [])], command);
    if (points === null) return null;
    const others = lines.filter((line) => line !== old);
    return { ...own, lines: points.length === 0 ? others : [...others, lineOf({ target, points })] };
  };
  const tracks = current.tracks.map((own) => drawnOn(own));
  const master = drawnOn(present(findLineHost(current, "master")));
  const kept = tracks.filter((own) => own !== null);
  if (master === null || kept.length < tracks.length) return null;
  return { ...current, tracks: kept, master: { ...current.master, lines: master.lines ?? [] } };
}
const VOLUME: LaneTarget = { type: "track_mix", param: "volume_db" };
const CUTOFF_OF = ({ devices }: Pick<Track, "devices">): LaneTarget => ({
  type: "device_param",
  device: devices.find(({ kind }) => kind === "filter")?.id ?? -1,
  param: "cutoff_hz",
});

/** 曲の線の依頼を、中身に当てるアプリ役。Undo は、`undone` に戻す。 */
export const lineApp = (undone: Project) => (request: Request, current: View) => {
  const answer = chainApp(request, current);
  if ("kind" in answer || request.op !== "dispatch") return answer;
  const { command } = request;
  if (command.type === "undo") return { ...answer, project: undone };
  if (!isLine(command)) return answer;
  const next = applied(current.project, command);
  return next === null
    ? { kind: "rejected" as const, message: "a point is already there" }
    : { ...answer, project: next };
};
