// aoto/no-raw-input: 文字を打つ欄は src/components/TextFields.tsx からだけ。
import { RuleTester } from "oxlint/plugins-dev";
import { describe, it } from "vitest";
import { noRawInput } from "./rawInput";

RuleTester.describe = (name, run) => {
  describe(name, run);
};
RuleTester.it = (name, run) => {
  it(name, run);
};

new RuleTester({ languageOptions: { sourceType: "module", parserOptions: { lang: "tsx" } } }).run(
  "no-raw-input",
  noRawInput,
  {
    valid: ["<EditInput text={name} />;", "<SearchInput value={typed} />;", "<select value={v} />;", "<p>input</p>;"],
    invalid: [
      { code: "<input defaultValue={name} />;", errors: [{ messageId: "raw", data: { tag: "input" } }] },
      { code: '<input type="range" />;', errors: [{ messageId: "raw" }] },
      { code: "<textarea>{text}</textarea>;", errors: [{ messageId: "raw", data: { tag: "textarea" } }] },
      { code: "<p contentEditable>{text}</p>;", errors: [{ messageId: "editable" }] },
    ],
  },
);
