// 曲に置く・置いたものを動かす依頼が、当てにしていること (src/logic/premise.ts)。
import type { SentCommand } from "./action";
import { placementIn } from "./clips";
import { sameClip, sceneThere, trackIn, type Between } from "./premiseParts";
import { sameLines, sameSongs, sameSpans } from "./songSpans";
import { sameRange } from "./songRuler";
import { endOfSong } from "./songSight";
import { changesOf, sameChangeAt, sameChanges } from "./songSignature";
import { sameTempos } from "./songTempo";

/** 曲に置く操作。 */
type PutCommand = Extract<SentCommand, { type: "arrange_scene" | "arrange_add" }>;
const isPut = (command: SentCommand): command is PutCommand =>
  command.type === "arrange_scene" || command.type === "arrange_add";
/** 置くところが、いまも曲の終わりで、下に何も無い。画面から置くのは終わりだけなので、置いてあるものを切ることはない。 */
const holdsPut = (command: PutCommand, between: Between): boolean =>
  command.start === endOfSong(between.now) &&
  (command.type === "arrange_scene" ? sceneThere(command, between) : sameClip(command, between));

type MoveCommand = Extract<
  SentCommand,
  { type: "arrange_move" | "arrange_trim" | "arrange_remove" | "arrange_duplicate" | "arrange_split" }
>;
const isMove = (command: SentCommand): command is MoveCommand =>
  ["arrange_move", "arrange_trim", "arrange_remove", "arrange_duplicate", "arrange_split"].includes(command.type);
/** もとのトラックと行き先の曲が、見ていたまま: 離す前に見せたもののほかは、切らない。消すのは、見ていた配置がまだあれば足りる。 */
const holdsMove = (command: MoveCommand, { seen, now }: Between): boolean => {
  const { track, placement } = command;
  if (command.type === "arrange_remove") {
    const home = trackIn(now, track);
    return typeof placement !== "number" && home !== undefined && placementIn(home, placement.clip) !== undefined;
  }
  const to = command.type === "arrange_move" ? command.to_track : null;
  return [track, to ?? track].every(
    (at) => trackIn(now, at) !== undefined && sameSpans(trackIn(seen, at), trackIn(now, at)),
  );
};

type OffsetCommand = Extract<SentCommand, { type: "arrange_offset" }>;
const isOffset = (command: SentCommand): command is OffsetCommand => command.type === "arrange_offset";
/** 配置がまだそこにあって、中身の始まりが、見ていたまま。 */
const holdsOffset = ({ track, placement }: OffsetCommand, { seen, now }: Between): boolean => {
  const offsetIn = (project: Between["now"]) => {
    const home = trackIn(project, track);
    return typeof placement === "number" ? undefined : home && placementIn(home, placement.clip)?.offset;
  };
  return offsetIn(now) === offsetIn(seen);
};

type FadeCommand = Extract<SentCommand, { type: "arrange_fade" }>;
const isFade = (command: SentCommand): command is FadeCommand => command.type === "arrange_fade";
/** 配置がまだそこにあって、長さと両端のフェードが、見ていたまま。 */
const holdsFade = ({ track, placement }: FadeCommand, { seen, now }: Between): boolean => {
  const own = (project: Between["now"]) => {
    const home = trackIn(project, track);
    return typeof placement === "number" ? undefined : home && placementIn(home, placement.clip);
  };
  const [before, after] = [own(seen), own(now)];
  return (
    before !== undefined &&
    after !== undefined &&
    after.end - after.start === before.end - before.start &&
    after.fade_in === before.fade_in &&
    after.fade_out === before.fade_out
  );
};

type SeveralCommand = Extract<SentCommand, { placements: unknown }>;
const isSeveral = (command: SentCommand): command is SeveralCommand => "placements" in command;
/** どのトラックの曲も、見ていたまま。名指しで消すだけなら、消すものが、まだ曲にあれば足りる。 */
const holdsSeveral = (command: SeveralCommand, { seen, now }: Between): boolean => {
  const { type, placements } = command;
  if (type !== "placements_remove" || placements === "all") return sameSongs(seen, now);
  return placements.every(({ clip }) => now.tracks.some((track) => placementIn(track, clip) !== undefined));
};

type TimeCommand = Extract<SentCommand, { type: "arrange_insert_time" | "arrange_delete_time" }>;
const isTime = (command: SentCommand): command is TimeCommand =>
  command.type === "arrange_insert_time" || command.type === "arrange_delete_time";
/** 範囲にしたループが、見ていたまま。抜くなら、曲も線も: 見せたもののほかは、消さない。 */
const holdsTime = ({ type }: TimeCommand, { seen, now }: Between): boolean =>
  sameRange(seen.transport.loop, now.transport.loop) &&
  (type === "arrange_insert_time" ||
    (sameSongs(seen, now) &&
      sameLines(seen, now) &&
      sameChanges(changesOf(seen), changesOf(now)) &&
      sameTempos(seen, now)));

type SignatureCommand = Extract<
  SentCommand,
  { type: "signature_change_set" | "signature_change_remove" | "signature_change_move" }
>;
const isSignature = (command: SentCommand): command is SignatureCommand =>
  ["signature_change_set", "signature_change_remove", "signature_change_move"].includes(command.type);
/** 指した拍の変化が、見ていたまま。変化に ID はないので、別のものに替わっていたら、触らない。 */
const holdsSignature = (command: SignatureCommand, { seen, now }: Between): boolean =>
  command.type === "signature_change_move"
    ? sameChangeAt(seen, now, command.from) && sameChangeAt(seen, now, command.to)
    : sameChangeAt(seen, now, command.at);

type TempoChanging = "tempo_change_set" | "tempo_change_remove" | "tempo_change_move";
type TempoCommand = Extract<SentCommand, { type: TempoChanging }>;
/** 途中のテンポの変化。どれかが替わっていたら、触らない。 */
const isTempo = (command: SentCommand): command is TempoCommand =>
  ["tempo_change_set", "tempo_change_remove", "tempo_change_move"].includes(command.type);

export type SongCommand =
  | TempoCommand
  | SignatureCommand
  | TimeCommand
  | PutCommand
  | MoveCommand
  | OffsetCommand
  | FadeCommand
  | SeveralCommand;
export const isSong = (command: SentCommand): command is SongCommand =>
  isTempo(command) ||
  isSignature(command) ||
  isTime(command) ||
  isPut(command) ||
  isMove(command) ||
  isOffset(command) ||
  isFade(command) ||
  isSeveral(command);
export function holdsSong(command: SongCommand, between: Between): boolean {
  if (isTempo(command)) return sameTempos(between.seen, between.now);
  if (isSignature(command)) return holdsSignature(command, between);
  if (isTime(command)) return holdsTime(command, between);
  if (isPut(command)) return holdsPut(command, between);
  if (isSeveral(command)) return holdsSeveral(command, between);
  if (isFade(command)) return holdsFade(command, between);
  return isOffset(command) ? holdsOffset(command, between) : holdsMove(command, between);
}
