// Command の引数を CLI に渡す順と、名前で渡す引数。どちらも、CLI の定義 (clap) から生成した表 (CLI_ORDER) に従う。
import { CLI_ORDER } from "../parameters";
import type { ChainPlace, Command } from "../types";
import { argument, quote } from "./cliWords";

/** 順に書く引数の名前。 */
export const wordsOf = (command: Command["type"]): readonly string[] => CLI_ORDER[command].words;

/** その名前の Command に、CLI の行があるか。 */
export const hasCliLine = (command: string): boolean => Object.hasOwn(CLI_ORDER, command);

/** デバイスを置く先のチェーン (`--chain 1.2`、外へ出すなら `--chain none`)。書いていなければ、いまのチェーンのまま: 引数ごとない。 */
export const chainWords = (chain: ChainPlace | undefined): string[] =>
  chain === undefined ? [] : ["--chain", chain === "none" ? chain : `${argument(chain.rack)}.${argument(chain.chain)}`];

/** 名前で渡す引数 1 つ (`--length=4`)。はい・いいえのものは、はいのときだけ、名前を書く (`--now`)。 */
function flag(name: string, value: unknown): string[] {
  if ((value ?? null) === null || value === false) return [];
  const option = `--${name.replaceAll("_", "-")}`;
  return [value === true ? option : `${option}=${quote(argument(value))}`];
}

/** 名前で渡す引数。書かなければ、省いたことになる。 */
export function flagWords(command: Command): string[] {
  if (command.type === "device_insert" || command.type === "device_move") return chainWords(command.chain);
  const fields: Record<string, unknown> = command;
  return CLI_ORDER[command.type].flags.flatMap((name) => flag(name, fields[name]));
}
