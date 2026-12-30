// 画面のどのボタンも、キーの登録簿 (src/logic/keymap.ts) の操作を名乗り、押すと、その操作が書いているとおりのものだけを送ること。
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { OpButton } from "../components/OpButton";
import { OPERATIONS } from "../logic/keymap";
import type { Operation } from "../logic/keyPress";
import { renderApp, requests, serve } from "./appHarness";
import { tick } from "./closeHarness";
import { SCREENS, STATE } from "./operationScreens";
import { nameOf } from "./screenSteps";

vi.mock(import("../api"));

beforeEach(() => {
  serve(STATE);
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  vi.mocked(api.pickAudioFile).mockResolvedValue("/Users/me/kick.wav");
  vi.mocked(api.pickMidiFile).mockResolvedValue("/Users/me/break.mid");
  vi.mocked(api.pickMidiFileToSave).mockResolvedValue("/Users/me/out.mid");
  vi.mocked(api.pickFolder).mockResolvedValue("/Volumes/Sound");
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/copy.aoto");
});

const buttons = () => screen.getAllByRole("button", { hidden: true });
const operationOf = (element: Element): Operation | undefined =>
  OPERATIONS.find(
    (operation) => operation.id === (element instanceof HTMLElement ? element.dataset["operation"] : undefined),
  );

/** 文書を替える・閉じる前に、録っている演奏を終えて曲に並べる (src/logic/performing.ts の `layFirst`)。 */
const LAYS_FIRST = "song_record_stop";

/** その操作が、アプリに送ってよいもの。 */
function allowed(operation: Operation | undefined): readonly string[] {
  if (operation === undefined) return [];
  const { produces } = operation;
  switch (produces.kind) {
    case "actions":
    case "pointer":
      return produces.commands;
    case "request":
      return produces.ops;
    case "file":
      return {
        new: ["new", LAYS_FIRST],
        open: ["open", LAYS_FIRST],
        save: ["save"],
        save_as: ["save"],
        close: ["quit", LAYS_FIRST],
      }[produces.action];
    case "ui":
      return [];
    default:
      return produces satisfies never;
  }
}

async function show(name: string) {
  serve(STATE);
  await renderApp();
  await SCREENS[name]?.();
}

/**
 * 1 つの画面を、いくつのテストに分けて押すか。ボタンごとに画面を作り直すので、部品が増えるほど長くかかる。
 * 分けておけば、どの 1 件も制限時間から遠い (マシンが忙しいときのために、時間も長くしてある)。押すボタンは減らない (番号を PARTS で割った余りで、どれかに必ず入る)。
 */
const PARTS = 4;
const PRESSES = Object.keys(SCREENS).flatMap((name) =>
  Array.from({ length: PARTS }, (_, part) => ({ name, part: part + 1, of: PARTS })),
);

/**
 * いま走っている「押して回る」仕事。制限時間を過ぎたテストは、失敗と決まったあとも裏で動き続け、次のテストの画面を消して
 * しまう。だから、過ぎたら次のボタンへ進まず (signal)、止まりきるまで次のテストを始めない (afterEach)。
 */
let running: Promise<unknown> = Promise.resolve();
afterEach(async () => {
  await running.catch(() => {});
});

/** 画面 `name` の `index` 番めのボタンを押して、操作に書いていないのに送られたもの。 */
async function pressed(name: string, index: number): Promise<string[]> {
  cleanup();
  await show(name);
  const element = buttons()[index];
  if (element === undefined) throw new Error(`${name}: ボタン ${index} がありません`);
  const before = requests().length;
  const may = allowed(operationOf(element));
  // 本物のブラウザでは、inert の中 (ダイアログのうしろ) は押せず、フォーカスも置けない。jsdom は守らないので、送るものだけを見る。
  const isReachable = element.closest("[inert]") === null;
  // ブラウザは、押したボタンにフォーカスを置く。押して自分が消えても、フォーカスは画面に残る。
  act(() => {
    element.focus();
  });
  fireEvent.click(element);
  // 選んでもらう (保存先など) のあとに続く依頼まで、出そろうのを待つ。
  await act(tick);
  const lost = isReachable && document.activeElement === document.body;
  const strangers = requests()
    .slice(before)
    .map((request) => (request.op === "dispatch" ? request.command.type : request.op))
    .filter((sent) => !may.includes(sent))
    .map((sent) => `${nameOf(element)}: ${sent}`);
  return lost ? [...strangers, `${nameOf(element)}: 押したあと、フォーカスが無くなった`] : strangers;
}

test.each(Object.keys(SCREENS))("every button on %s names a registered operation", async (name) => {
  await show(name);
  const strangers = buttons().filter((element) => operationOf(element) === undefined);
  expect(
    strangers.map((element) => nameOf(element)),
    "ボタンは src/components/OpButton.tsx で描き、`operation` に src/logic/keymap.ts の操作の id を書いてください。",
  ).toEqual([]);
});

/** 画面 `name` の、`part` 番めの組のボタンを、1 つずつ押して回る。 */
async function pressAll(name: string, part: number, signal: AbortSignal): Promise<string[]> {
  await show(name);
  const wrong: string[] = [];
  for (const index of buttons().keys()) {
    if (index % PARTS !== part - 1) continue;
    signal.throwIfAborted();
    // oxlint-disable-next-line no-await-in-loop -- 1 つ押すたびに、同じ画面を作り直す
    wrong.push(...(await pressed(name, index)));
  }
  return wrong;
}

test.for(PRESSES)(
  "pressing any button on $name sends only what its operation says (part $part of $of)",
  { timeout: 20_000 },
  async ({ name, part }, { signal }) => {
    const work = pressAll(name, part, signal);
    running = work;
    expect(
      await work,
      "ボタンの `operation` が、押したときに送るものと違うか、押したあとフォーカスが無くなりました。",
    ).toEqual([]);
  },
);

test("a button cannot name an operation that is not in the table", () => {
  // @ts-expect-error -- 登録簿に無い名前は、型が通らない
  render(<OpButton operation="both_panels">Both</OpButton>);
  expect(operationOf(screen.getByRole("button"))).toBeUndefined();
});
