// Command を足すたびに行が増える一覧は、名前の順に並べる。どの PR も末尾に足すと、同じ行でぶつかる。
import { expect, test } from "vitest";
import { cliOnly, cliOnlyRequests } from "../cliOnly";
import { WHOLE_STEPS } from "../logic/wholeSteps";

test.each([
  { list: "src/cliOnly.ts の cliOnly", names: Object.keys(cliOnly) },
  { list: "src/cliOnly.ts の cliOnlyRequests", names: Object.keys(cliOnlyRequests) },
  { list: "src/logic/wholeSteps.ts の WHOLE_STEPS", names: Object.keys(WHOLE_STEPS) },
])("the entries of $list are sorted by name", ({ list, names }) => {
  expect(
    names,
    `${list} は、名前の順 (ABC 順) に並べてください。下の差分で動いている行を、その場所へ移す (末尾に足すと、別の PR の行とぶつかる)。`,
  ).toEqual(names.toSorted());
});
