import { expect, test } from "vitest";
import { chainText } from "./chain";

test("a full chain says how many devices it takes, by the table", () => {
  expect(chainText({ name: "full" })).toBe("デバイスは、音源のほかに 15 個までです。足す前に、1 つ消してください");
});

test("a place says where the device can go instead", () => {
  const of = { position: 1, first: 2, last: 4 };
  expect(chainText({ name: "no_such_position", of })).toContain("置けるのは、音源のうしろです");
  expect(chainText({ name: "no_such_note_position", of })).toContain("置けるのは、音源の前です");
});
