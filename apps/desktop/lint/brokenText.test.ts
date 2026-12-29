// aoto/no-broken-text: 日本語の文を、JSX の行の折り返しで切らない。
import { RuleTester } from "oxlint/plugins-dev";
import { describe, it } from "vitest";
import { noBrokenText } from "./brokenText";

RuleTester.describe = (name, run) => {
  describe(name, run);
};
RuleTester.it = (name, run) => {
  it(name, run);
};

const broken = (left: string, right: string) => ({ messageId: "broken", data: { left, right } });

new RuleTester({ languageOptions: { sourceType: "module", parserOptions: { lang: "tsx" } } }).run(
  "no-broken-text",
  noBrokenText,
  {
    valid: [
      "<p>曲はまだ空です。 ここに並びます。</p>;",
      "<p>\n  曲はまだ空です。\n</p>;",
      "<p>\n  別のフォルダにするなら、\n  {elsewhere}で選びます。\n</p>;",
      "<p>\n  曲は\n  <b>空</b>\n  です。\n</p>;",
      "<p>\n  Nothing is\n  here yet.\n</p>;",
      "<p>{EMPTY}</p>;",
      'const EMPTY = "曲は" +\n  "空です。";',
    ],
    invalid: [
      { code: "<p>\n  置いたものは、\n  ドラッグで動かせます。\n</p>;", errors: [broken("、", "ド")] },
      { code: "<p>\n  曲は空です。Session\n  の画面で置きます。\n</p>;", errors: [broken("n", "の")] },
      { code: "<p>\n  置くのは\n  Session\n</p>;", errors: [broken("は", "S")] },
      { code: "<p>\n  曲\n\n  は  \n  空\n</p>;", errors: [broken("曲", "は"), broken("は", "空")] },
      { code: "<p>\n  （空）\n  (empty)\n</p>;", errors: [broken("）", "(")] },
    ],
  },
);
