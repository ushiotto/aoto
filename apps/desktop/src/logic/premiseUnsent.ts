// まだ画面から送らない編集 (src/cliOnly.ts)。送る直前に確かめることも、まだない (src/logic/premise.ts)。
import type { SentCommand } from "./action";

/** 曲の配置と曲への戻し、いくつものノートの編集、ラックのマクロ。 */
type Unsent = Extract<
  SentCommand,
  { placement: unknown } | { now: unknown } | { notes: unknown } | { type: `macro_${string}` }
>;
export const isUnsent = (command: SentCommand): command is Unsent =>
  command.type.startsWith("macro_") || ["placement", "now", "notes"].some((key) => key in command);
