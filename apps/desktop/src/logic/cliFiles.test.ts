import { expect, test } from "vitest";
import { FILE_CLI } from "./cliFiles";
import { FILE_ACTIONS } from "./fileRequests";

test("every file action says how to do the same from the CLI", () => {
  expect(Object.keys(FILE_CLI).toSorted()).toEqual([...FILE_ACTIONS].toSorted());
  for (const line of Object.values(FILE_CLI)) expect(line).toMatch(/^aoto --live (new|open|save|quit)( |$)/u);
});
