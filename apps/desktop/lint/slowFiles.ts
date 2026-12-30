// 1 つのテストファイルにかけてよい秒。1 ファイルは 1 つの作業者でしか動かないので、長いファイルが 1 つあると、CI の画面の検査の全部がそれを待つ。
// Rust の 1 つのテストの上限は scripts/ci-tests.py の LIMIT。
import type { Reporter } from "vitest/node";

/** CI の実行機の速さは回によって 1.7 倍違うので、いちばん遅い回でも届かないところ。 */
export const LIMIT_S = 180;

/** 上限を超えたファイルを言う。なければ null。 */
export function tooSlow(files: readonly { name: string; ms: number }[]): string | null {
  const over = files.filter(({ ms }) => ms > LIMIT_S * 1000).toSorted((a, b) => b.ms - a.ms);
  if (over.length === 0) return null;
  return [
    `error: 1 つで ${LIMIT_S} 秒を超えるテストファイルがあります。1 つのファイルは分けて動かせないので、CI の全部がこれを待ちます。`,
    ...over.map(({ name, ms }) => `  - ${(ms / 1000).toFixed(0)} 秒: ${name}`),
    "中身を減らさずに、ファイルを分けてください (例: src/test/operationPresses.ts の PARTS を増やし、operations<番号>.test.tsx を足す)。",
  ].join("\n");
}

/** 上限を超えたファイルがあれば、全部が通っていても落とす。 */
export const slowFiles: Reporter = {
  onTestRunEnd(modules) {
    const said = tooSlow(
      modules.map((module) => ({ name: module.relativeModuleId, ms: module.diagnostic().duration })),
    );
    if (said === null) return;
    process.stderr.write(`${said}\n`);
    process.exitCode = 1;
  },
};
