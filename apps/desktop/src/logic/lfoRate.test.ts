import { expect, test } from "vitest";
import { barOf, namedRate, rateChoices, rateIn, rateText, sameRate, typedRate } from "./lfoRate";

const FOUR = { numerator: 4, denominator: 4 };
const THREE = { numerator: 3, denominator: 4 };

test("the names go both ways, from the shortest to the longest", () => {
  const choices = rateChoices(FOUR);
  expect(choices.map(({ name }) => name)).toEqual([
    "1/16T",
    "1/16",
    "1/8T",
    "1/16D",
    "1/8",
    "1/4T",
    "1/8D",
    "1/4",
    "1/2T",
    "1/4D",
    "1/2",
    "1/2D",
    "1 小節",
    "2 小節",
    "4 小節",
    "8 小節",
  ]);
  for (const { name, beats } of choices) expect(rateText({ beats }, FOUR)).toBe(name);
  expect(namedRate({ beats: 0.25 }, FOUR)?.name).toBe("1/16");
  expect(namedRate({ beats: 0.333333333333 }, FOUR)?.name).toBe("1/8T");
});

test("a bar follows the signature, and a length without a name is said in beats", () => {
  expect(barOf({ numerator: 7, denominator: 8 })).toBe(3.5);
  expect(rateText({ beats: 4 }, THREE)).toBe("4 拍");
  expect(rateText({ beats: 3 }, FOUR)).toBe("1/2D");
  // 1 小節と同じ長さの付点は、小節で呼ぶ。
  expect(rateText({ beats: 3 }, THREE)).toBe("1 小節");
  expect(rateChoices(THREE).filter(({ beats }) => beats === 3)).toHaveLength(1);
  expect(rateText({ beats: 1.23456 }, FOUR)).toBe("1.2346 拍");
  expect(rateText({ hz: 0.5 }, FOUR)).toBe("0.5 Hz");
});

test("nothing longer than the app takes is offered", () => {
  const long = rateChoices({ numerator: 99, denominator: 4 });
  expect(Math.max(...long.map(({ beats }) => beats))).toBeLessThanOrEqual(256);
});

test("typing begins with the same speed in the other unit", () => {
  expect(rateIn("hz", { beats: 4 }, 120)).toBe("0.5");
  expect(rateIn("beats", { hz: 0.5 }, 120)).toBe("4");
  expect(rateIn("beats", { beats: 3 }, 120)).toBe("3");
  expect(rateIn("hz", { hz: 2 }, 120)).toBe("2");
});

test("only a positive number is a rate", () => {
  expect(typedRate("hz", " 0.5 ")).toEqual({ hz: 0.5 });
  expect(typedRate("beats", "3")).toEqual({ beats: 3 });
  for (const wrong of ["", " ", "0", "-1", "x", "Infinity"]) expect(typedRate("beats", wrong)).toBeNull();
  expect(sameRate({ hz: 1 }, { beats: 1 })).toBe(false);
  expect(sameRate({ beats: 1 }, { beats: 1 })).toBe(true);
  expect(sameRate({ hz: 1 }, { hz: 1 })).toBe(true);
});
