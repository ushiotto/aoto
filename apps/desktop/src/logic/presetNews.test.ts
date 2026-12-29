import { expect, test } from "vitest";
import { cleared, newsPlace, told, waitingText, type PresetNews } from "./presetNews";

const NONE: PresetNews = new Map();
const result = (id: number, texts: string[], bad = false) => ({ id, bad, texts });

test("a place is a panel in a document", () => {
  const places = [
    newsPlace("a.0", { host: 10, device: null }),
    newsPlace("a.0", { host: 10, device: 4 }),
    newsPlace("a.0", { host: "master", device: null }),
    newsPlace("a.1", { host: 10, device: null }),
    newsPlace("a.0", { host: 10, device: null, into: { rack: 70, chain: 4 } }),
    newsPlace("a.0", { host: 10, device: null, into: { rack: 70, chain: 5 } }),
    newsPlace("a.0", "folder"),
  ];
  expect(new Set(places).size).toBe(7);
});

test("a result that was waited for keeps what is worth knowing of the ones before it, a new one starts over", () => {
  const plain = told(NONE, "x", result(1, ["A"]), false);
  const more = told(plain, "x", result(2, ["B", "3 envelopes"]), true);
  const bad = told(more, "x", result(3, ["no"], true), true);
  const last = told(bad, "x", result(4, ["C"]), true);
  expect(last.get("x")?.map(({ id }) => id)).toEqual([2, 3, 4]);
  expect(told(last, "x", result(5, ["D"]), false).get("x")).toEqual([result(5, ["D"])]);
  expect(told(last, "y", result(5, ["D"]), true).get("x")).toHaveLength(3);
  expect(cleared(last, "x").has("x")).toBe(false);
  expect(cleared(last, "y")).toBe(last);
});

test("what is being loaded here is named, with how many wait behind it", () => {
  const waiting = [
    { id: 1, at: "x", name: "factory:Deep  Kick" },
    { id: 2, at: "y", name: "B" },
    { id: 3, at: "x", name: "C" },
  ];
  expect(waitingText(waiting, "x")).toBe("「Deep:空白×2:Kick」を当てています (あと 1 件)…");
  expect(waitingText(waiting, "y")).toBe("「B」を当てています…");
  expect(waitingText(waiting, "z")).toBeNull();
});
