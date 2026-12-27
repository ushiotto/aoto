// 画面の下に出す CLI の行の組み立て: サブコマンドと引数の並べ方と、どの依頼にも付く前提。
import type { Expected } from "../types";
import { quote } from "./cliWords";

/**
 * 起動中のアプリに対して実行する CLI の行。サブコマンドとその引数を先に書き、`options` (`--expected-revision 12` など) は
 * そのあとに置く: 行は長いので、狭い画面で切れても「何をしたか」が残る (前提は、どの操作にも付く同じ形のもの)。
 * `flags` (`--overwrite` など、その操作だけのもの) は、サブコマンドのすぐ後ろに置く。
 *
 * `-` で始まる引数 (負の数、`-` で始まる名前) は、オプションと読まれないよう、`--` のうしろに置く。`--` のうしろには
 * オプションを書けないので、そのときは「`-` で始まらない引数、オプション、`--`、残りの引数」の順になる
 * (`aoto --live device-set-param id:7 id:12 gain_db --expected-revision 12 -- -3`)。
 */
export function liveLine(
  subcommand: string,
  words: readonly string[],
  options: readonly string[] = [],
  flags: readonly string[] = [],
): string {
  const dashed = words.findIndex((word) => word.startsWith("-"));
  const plain = dashed === -1 ? words : words.slice(0, dashed);
  const rest = dashed === -1 ? [] : ["--", ...words.slice(dashed).map((word) => quote(word))];
  return ["aoto", "--live", subcommand, ...flags, ...plain.map((word) => quote(word)), ...options, ...rest].join(" ");
}

/**
 * 行に添えるオプション (`--expected-document 9f3c2a1b00e4d571.2 --expected-revision 12 --gesture tempo:12`)。
 * 前提が付いた行は、あとで実行しても、見ていた文書の見ていた状態にしか当たらない (違っていれば CLI が断る)。
 */
export function optionWords(expected: Expected, gesture?: string): string[] {
  const { expected_document: document, expected_revision: revision } = expected;
  return [
    ...(document === undefined ? [] : ["--expected-document", quote(document)]),
    ...(revision === undefined ? [] : ["--expected-revision", String(revision)]),
    ...(gesture === undefined ? [] : ["--gesture", quote(gesture)]),
  ];
}
