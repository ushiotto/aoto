// 「GUI でできる操作はすべて CLI でもできる」の裏側: CLI にしか無い操作を見えるようにする。
// Rust の Command (生成された src/bindings/Command.ts) の variant は、画面のコードが組み立てているか、
// src/cliOnly.ts に理由つきで載っているかの、どちらか一方でなければならない。
// Command ではない操作 (新規・開く・保存など、生成された src/bindings/Request.ts の op) も同じ。
import { expect, test } from "vitest";
import { cliOnly, cliOnlyRequests } from "../cliOnly";
import { commandBuilders, commandVariants, guiSources, isCalled, requestBuilders, requestOps } from "./sources";

const variants = commandVariants();
const listed = Object.keys(cliOnly);
// 割り当ての先の名前 (`{ type: "clip_launch", … }`) は、送る Command ではないので、組み立てに数えない。
const sources = guiSources().filter(({ path }) => path !== "cliOnly.ts" && path !== "logic/mapTargets.ts");
const builders = commandBuilders(sources, variants);
const dead = builders.filter((builder) => !isCalled(builder, sources));
/** 画面から実行できる variant。 */
const reachable = new Set(builders.filter((builder) => !dead.includes(builder)).flatMap((builder) => builder.variants));

const missing = variants.filter((variant) => !reachable.has(variant) && !listed.includes(variant));
const stale = listed.filter((variant) => reachable.has(variant));
const unknown = listed.filter((variant) => !variants.includes(variant));
const unexplained = Object.entries(cliOnly)
  .filter(([, reason]) => reason.trim().length < 10)
  .map(([variant]) => variant);

const ops = requestOps();
const listedOps = Object.keys(cliOnlyRequests);
const opBuilders = requestBuilders(sources, ops);
/** 画面から送られる op。 */
const sentOps = new Set(
  opBuilders.filter((builder) => isCalled(builder, sources)).flatMap((builder) => builder.variants),
);
const missingOps = ops.filter((op) => !sentOps.has(op) && !listedOps.includes(op));
const staleOps = listedOps.filter((op) => sentOps.has(op));
const unknownOps = listedOps.filter((op) => !ops.includes(op));
const unexplainedOps = Object.entries(cliOnlyRequests)
  .filter(([, reason]) => reason.trim().length < 10)
  .map(([op]) => op);

test("the names of MIDI mapping targets cannot be sent as Commands", () => {
  const targets = guiSources().find(({ path }) => path === "logic/mapTargets.ts");
  expect(targets?.text, "src/logic/mapTargets.ts は、Command を扱わない (上で、組み立てに数えていない)。").not.toMatch(
    /\bCommand\b|ScreenCommand|from "\.\/action"/u,
  );
});

test("the generated Command union is readable", () => {
  expect(variants.length).toBeGreaterThan(0);
  expect(new Set(variants).size).toBe(variants.length);
});

test("every Command is reachable from the GUI or listed in src/cliOnly.ts", () => {
  expect(
    missing,
    [
      `画面から実行できず、src/cliOnly.ts にも載っていない Command があります: ${missing.join(", ")}`,
      "直し方は 2 つあります。",
      '  1. 画面に操作を足す: src/logic/ に Command を返す関数 ({ type: "<variant>", ... }) を書いて単体テストを足し、',
      "     コンポーネントから run(その関数(...)) と呼ぶ。src/test/ に、その操作で Command が送られることのテストも足す。",
      '  2. いまは CLI だけにする: src/cliOnly.ts に `<variant>: "画面に無い理由"` を 1 行足す。',
    ].join("\n"),
  ).toEqual([]);
});

test("every Command builder in src/logic is called from the GUI", () => {
  expect(
    dead.map((builder) => `${builder.path}: ${builder.name} (${builder.variants.join(", ")})`),
    [
      "どこからも呼ばれていない Command の組み立て関数があります。これらは「画面から実行できる」とは数えません。",
      "コンポーネントかフックから run(その関数(...)) と呼ぶか、要らなければ消してください。",
    ].join("\n"),
  ).toEqual([]);
});

test("src/cliOnly.ts lists only commands that really have no GUI", () => {
  expect(
    stale,
    `src/cliOnly.ts に載っているのに、画面から実行できる Command があります: ${stale.join(", ")}。画面に操作が入ったので、src/cliOnly.ts からその行を消してください。`,
  ).toEqual([]);
  expect(
    unknown,
    `src/cliOnly.ts に、Command に無い名前があります: ${unknown.join(", ")}。Rust 側で消えたか名前が変わったので、その行を消すか直してください。`,
  ).toEqual([]);
});

test("every entry of src/cliOnly.ts says why", () => {
  expect(unexplained, `src/cliOnly.ts の ${unexplained.join(", ")} に、画面に無い理由を 1 行書いてください。`).toEqual(
    [],
  );
});

test("the generated Request union is readable", () => {
  expect(ops.length).toBeGreaterThan(0);
  expect(new Set(ops).size).toBe(ops.length);
});

test("every Request is sent by the GUI or listed in src/cliOnly.ts", () => {
  expect(
    missingOps,
    [
      `画面から送られず、src/cliOnly.ts の cliOnlyRequests にも載っていない依頼 (Request の op) があります: ${missingOps.join(", ")}`,
      "直し方は 2 つあります。",
      '  1. 画面に操作を足す: src/logic/ に依頼を返す関数 ({ op: "<名前>", ... }) を書いて単体テストを足し、',
      "     フックから src/api.ts の関数に渡す。画面の下に出る行は src/logic/cli.ts の requestToCli に足す。",
      '  2. いまは CLI だけにする: src/cliOnly.ts の cliOnlyRequests に `<名前>: "画面に無い理由"` を 1 行足す。',
    ].join("\n"),
  ).toEqual([]);
});

test("cliOnlyRequests lists only requests that really have no GUI", () => {
  expect(
    staleOps,
    `cliOnlyRequests に載っているのに、画面から送られる依頼があります: ${staleOps.join(", ")}。src/cliOnly.ts からその行を消してください。`,
  ).toEqual([]);
  expect(
    unknownOps,
    `cliOnlyRequests に、Request に無い名前があります: ${unknownOps.join(", ")}。Rust 側で消えたか名前が変わったので、その行を消すか直してください。`,
  ).toEqual([]);
  expect(
    unexplainedOps,
    `cliOnlyRequests の ${unexplainedOps.join(", ")} に、画面に無い理由を 1 行書いてください。`,
  ).toEqual([]);
});
