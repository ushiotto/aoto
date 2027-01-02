// 曲を持つトラックの並んだプロジェクト (配置を動かすテストのため)。
import type { PlacementSummary, Project } from "../types";
import { project, track } from "./fixtures";

const { song: _, ...PLAIN } = track();

/** ID が 10, 11, … のノートのトラック。最後の 1 本 (ID 99) は、空のオーディオトラック。並びが null なら、まだ届いていない曲。 */
export const songProject = (...songs: (PlacementSummary[] | null)[]): Project => {
  const notes = songs.map((placements, at) =>
    Object.assign({ ...PLAIN }, { id: 10 + at, name: `T${at + 1}`, song: { at: 1, list: placements } }),
  );
  return project({ tracks: [...notes, { ...PLAIN, id: 99, name: "Voice", role: "audio" as const, devices: [] }] });
};
