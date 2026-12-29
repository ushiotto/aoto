// 曲に置く・置いたものを動かす依頼が、当てにしていること (src/logic/premise.ts)。
import type { SentCommand } from "./action";
import { sameClip, sceneThere, trackIn, type Between } from "./premiseParts";
import { sameSpans } from "./songSpans";
import { endOfSong } from "./songSight";

/** 曲に置く操作。 */
type PutCommand = Extract<SentCommand, { type: "arrange_scene" | "arrange_add" }>;
const isPut = (command: SentCommand): command is PutCommand =>
  command.type === "arrange_scene" || command.type === "arrange_add";
/** 置くところが、いまも曲の終わりで、下に何も無い。画面から置くのは終わりだけなので、置いてあるものを切ることはない。 */
const holdsPut = (command: PutCommand, between: Between): boolean =>
  command.start === endOfSong(between.now) &&
  (command.type === "arrange_scene" ? sceneThere(command, between) : sameClip(command, between));

type MoveCommand = Extract<SentCommand, { type: "arrange_move" }>;
const isMove = (command: SentCommand): command is MoveCommand => command.type === "arrange_move";
/** もとのトラックと行き先の曲が、見ていたまま: 離す前に見せたもののほかは、切らない。 */
const holdsMove = ({ track, to_track: to }: MoveCommand, { seen, now }: Between): boolean =>
  [track, to ?? track].every((at) => trackIn(now, at) !== undefined && sameSpans(trackIn(seen, at), trackIn(now, at)));

export type SongCommand = PutCommand | MoveCommand;
export const isSong = (command: SentCommand): command is SongCommand => isPut(command) || isMove(command);
export const holdsSong = (command: SongCommand, between: Between): boolean =>
  isPut(command) ? holdsPut(command, between) : holdsMove(command, between);
