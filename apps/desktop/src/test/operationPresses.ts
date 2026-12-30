// 画面のどのボタンも、押すと、その操作 (src/logic/keymap.ts) が書いているとおりのものだけを送ること。1 組ずつ、別のファイル
// (operations1.test.tsx から) で押す: 1 つのファイルは 1 つの作業者でしか動かないので、1 つに置くと、CI の画面の検査の全部がこれを待つ。
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { OPERATIONS } from "../logic/keymap";
import type { Operation } from "../logic/keyPress";
import { renderApp, requests, serve } from "./appHarness";
import { tick } from "./closeHarness";
import { SCREENS, STATE } from "./operationScreens";
import { nameOf } from "./screenSteps";

/** 選ぶ窓と確かめる窓に、いつも同じ答えを返す。 */
export function answerDialogs(): void {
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
}

export const buttons = () => screen.getAllByRole("button", { hidden: true });
export const operationOf = (element: Element): Operation | undefined =>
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

export async function show(name: string) {
  serve(STATE);
  await renderApp();
  await SCREENS[name]?.();
}

/**
 * 1 つの画面のボタンを、いくつの組に分けて押すか。ボタンごとに画面を作り直すので、部品が増えるほど長くかかる。
 * 押すボタンは減らない (番号を PARTS で割った余りで、どれかの組に必ず入る)。1 ファイルの秒が上限 (lint/slowFiles.ts) に近づいたら、
 * これを増やして、operations<番号>.test.tsx を足す (足さないと operations.test.tsx が落ちる)。
 */
export const PARTS = 4;

/**
 * いま走っている「押して回る」仕事。制限時間を過ぎたテストは、失敗と決まったあとも裏で動き続け、次のテストの画面を消して
 * しまう。だから、過ぎたら次のボタンへ進まず (signal)、止まりきるまで次のテストを始めない (afterEach)。
 */
let running: Promise<unknown> = Promise.resolve();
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

/** どの画面の、`part` 番めの組も押すテストを並べる。`vi.mock(import("../api"))` は、呼ぶファイルが書く。 */
export function pressButtons(part: number): void {
  answerDialogs();
  afterEach(async () => {
    await running.catch(() => {});
  });

  test.for(Object.keys(SCREENS).map((name) => ({ name, part, of: PARTS })))(
    "pressing any button on $name sends only what its operation says (part $part of $of)",
    { timeout: 20_000 },
    async ({ name }, { signal }) => {
      const work = pressAll(name, part, signal);
      running = work;
      expect(
        await work,
        "ボタンの `operation` が、押したときに送るものと違うか、押したあとフォーカスが無くなりました。",
      ).toEqual([]);
    },
  );
}
