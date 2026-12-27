import { expect, test } from "vitest";
import { liveLine, optionWords } from "./cliLine";

test("a word that starts with a dash goes behind the options", () => {
  const options = optionWords({ expected_document: "9f3c2a1b00e4d571.0", expected_revision: 3 }, "tempo:1");
  expect(liveLine("a", ["b c", "-3", "d"], options, ["--flag"])).toBe(
    "aoto --live a --flag 'b c' --expected-document 9f3c2a1b00e4d571.0 --expected-revision 3 --gesture tempo:1 -- -3 d",
  );
  expect(liveLine("a", ["b"], optionWords({}))).toBe("aoto --live a b");
});
