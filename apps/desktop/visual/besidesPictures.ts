// 画像の違いのほかに見つかったことを、いちばん最後にまとめて言う。
//
// 画面を変えた PR では、画像の違いで何件も落ちるのがふつうなので、その中に 1 件だけある「はみ出している」は、長いログに埋もれて
// 見落とされる (#407 で、2 回の CI のあいだ気づかれなかった)。
import type { FullConfig, Reporter, TestCase, TestResult } from "@playwright/test/reporter";

/** 落ちたテスト 1 つ。`errors` は、その中で見つかったこと。 */
export interface Failure {
  name: string;
  errors: readonly string[];
}

// oxlint-disable-next-line no-control-regex -- 端末の色の指定を外す
const COLOURS = /\u001B\[[0-9;]*m/gu;
/** 基準の画像と違う・基準がない、と言う文 (Playwright のもの)。 */
const PICTURE = /toHaveScreenshot|A snapshot doesn't exist/u;

/** 1 つの文から、わけの 1 行めと、見つかったものの行。 */
function gist(error: string): string[] {
  const lines = error.split("\n");
  const found = lines.filter((line) => /^\s*\+ {2,}\S/u.test(line)).map((line) => line.replace(/^\s*\+\s+/u, ""));
  return [`    ${lines[0] ?? ""}`, ...found.map((line) => `      ${line}`)];
}

/** 画像の違いのほかに見つかったこと。なければ null。 */
export function besidesPictures(failures: readonly Failure[]): string | null {
  const lines: string[] = [];
  let count = 0;
  for (const { name, errors } of failures) {
    const others = errors.map((error) => error.replaceAll(COLOURS, "")).filter((error) => !PICTURE.test(error));
    if (others.length === 0) continue;
    count += 1;
    lines.push(`- ${name}`, ...others.flatMap((error) => gist(error)));
  }
  if (count === 0) return null;
  return [`画像の違いのほかに、直すところが ${count} 件あります (基準の画像を新しくしても直りません):`, ...lines].join(
    "\n",
  );
}

export default class BesidesPictures implements Reporter {
  readonly #failures: Failure[] = [];

  onBegin(_config: FullConfig) {
    this.#failures.length = 0;
  }

  onTestEnd(test: TestCase, result: TestResult) {
    const errors = result.errors.map(({ message, value }) => message ?? value ?? "");
    if (errors.length > 0) this.#failures.push({ name: test.titlePath().filter(Boolean).join(" › "), errors });
  }

  onEnd() {
    const said = besidesPictures(this.#failures);
    if (said !== null) process.stdout.write(`\n${said}\n`);
  }
}
