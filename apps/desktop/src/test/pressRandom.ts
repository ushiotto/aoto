// でたらめに押す (appPressRandom.test.tsx): 押すことのあいだに、始める・終える・断られる・答えが遅れる・CLI が始めるを混ぜる。
import { act, fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import { partNameOf, PRESSES } from "../hooks/usePresses";
import type { Request } from "../types";
import { requests } from "./appHarness";
import { settled } from "./chainHarness";
import { track } from "./fixtures";
import { lfoSong } from "./lfoFixtures";
import { cliLearns, key, learned, MAP, midi, press } from "./pressHarness";

const OTHERS = Array.from({ length: 6 }, (_, at) => ({ id: 40 + at, name: `T${at}` }));
export const SONG = { ...lfoSong(), tracks: [...lfoSong().tracks, ...OTHERS.map((one) => track(one))] };
/** 名前と、送ったものの中での呼び方。Bass の音量だけが、LFO の Map でも選べる。 */
export const PARTS = [{ id: 10, name: "Bass" }, ...OTHERS].flatMap(({ id, name }) => [
  { button: `${name} の音量を上げる`, id: `${id}/volume_db` },
  { button: `${name} のパンを上げる`, id: `${id}/pan` },
]);

/** 名前で部品を探す。役割から探すと遅い (部品の数だけ、何度も押す)。 */
const partNamed = (name: string): HTMLElement => {
  const found = document.querySelector<HTMLElement>(`[aria-label="${name}"]`);
  if (found === null) throw new Error(`${name} がありません`);
  return found;
};

/** 0 以上 1 未満の、種で決まる数 (mulberry32)。 */
function dice(seed: number) {
  let state = seed;
  return () => {
    state = Math.imul(state + 0x6d_2b_79_f5, 1);
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4_294_967_296;
  };
}

const commandsOf = (request: Request) => {
  if (request.op === "dispatch") return [request.command];
  return "commands" in request ? request.commands : [];
};
const nameOf = (target: object) => {
  const at = "track" in target ? JSON.stringify(target.track).replaceAll(/\D/gu, "") : "10";
  return `${at}/${"param" in target ? String(target.param) : "?"}`;
};
/** 送ったものを、どの部品の、何か、で言う (`edit 40/pan`)。 */
export const sentOf = (): string[] =>
  requests().flatMap((request) => {
    if (request.op === "midi_learn") return request.target === null ? [] : [`midi ${nameOf(request.target)}`];
    return commandsOf(request).map((one) =>
      one.type === "lfo_set_depth" ? `lfo ${nameOf(one.target)}` : `edit ${nameOf(one)}`,
    );
  });

const nothing = () => {};
/** 答えを待たせる口。 */
function gate() {
  const original = vi.mocked(api.execute).getMockImplementation();
  let answers = Promise.resolve();
  let release = nothing;
  vi.mocked(api.execute).mockImplementation(async (request) => {
    if (request.op !== "midi_status") await answers;
    const outcome = await original?.(request);
    if (outcome === undefined) throw new Error("serve() を先に呼ぶ");
    return outcome;
  });
  return {
    hold: () => {
      release();
      answers = new Promise((resolve) => {
        release = resolve;
      });
    },
    release: () => {
      release();
    },
  };
}

/** キーで押す: 既定の動きが残っていれば、ブラウザがボタンを押す。 */
const byKey = (on: HTMLElement, name: "Enter" | " ", between: () => void) => {
  on.focus();
  const goes = key(name);
  if (name === "Enter" && goes) fireEvent.click(on);
  between();
  if (fireEvent.keyUp(on, { key: name }) && name === " " && goes) fireEvent.click(on);
};

/** 押し下げたときに決まっていた行き先。 */
function ownerOf(on: HTMLElement): string {
  const { mode, names } = PRESSES.now();
  if (mode.kind !== "lfo") return mode.kind;
  return names.has(partNameOf(on) ?? "") ? "lfo" : "edit";
}

type Gate = ReturnType<typeof gate>;
const clickAll = (name: string) => {
  for (const each of screen.queryAllByRole("button", { name })) fireEvent.click(each);
};
/** 押すことのほかに、起こること。 */
const events = (answers: Gate): (() => void)[] => [
  () => {
    clickAll(MAP);
  },
  () => {
    clickAll("割り当てる");
  },
  () => {
    // 何も選んでいないときの Escape は、設定を閉じるだけ。
    if (PRESSES.now().mode.kind !== "edit") key("Escape");
  },
  cliLearns,
  learned,
  () => {
    midi.refusing = !midi.refusing;
  },
  answers.hold,
  answers.release,
];

interface Pressed {
  id: string;
  /** 押し下げたときの持ち主。 */
  owner: string;
  /** 押しているあいだにも、何か起きたか。 */
  between: boolean;
}

/** `seed` の順に、どの部品も 1 度ずつ押す。あいだにも、押しているあいだにも、何かが起きる。 */
export async function play(seed: number): Promise<Pressed[]> {
  const roll = dice(seed);
  const answers = gate();
  const happenings = events(answers);
  const happen = () => {
    act(() => happenings[Math.floor(roll() * happenings.length)]?.());
  };
  const pushOne = (part: (typeof PARTS)[number]): Pressed => {
    const on = partNamed(part.button);
    const between = roll() < 0.4;
    const pressed = { id: part.id, owner: ownerOf(on), between };
    const during = between ? happen : () => {};
    const how = roll();
    if (how < 0.6) {
      press.down(on);
      during();
      press.up(on);
    } else byKey(on, how < 0.8 ? "Enter" : " ", during);
    return pressed;
  };
  const order = PARTS.map((part) => ({ part, at: roll() })).toSorted((a, b) => a.at - b.at);
  const pressed: Pressed[] = [];
  /* oxlint-disable no-await-in-loop -- 起こる順が、確かめることそのもの */
  for (const { part } of order) {
    for (let count = Math.floor(roll() * 3); count > 0; count -= 1) {
      happen();
      if (roll() < 0.5) await settled();
    }
    pressed.push(pushOne(part));
    if (roll() < 0.5) await settled();
  }
  answers.release();
  for (let turn = 0; turn < 20; turn += 1) await settled();
  /* oxlint-enable no-await-in-loop */
  return pressed;
}

/** おかしなもの: 2 つ以上送った、押し下げたときの持ち主でないものが受け取った、途中で何も起きていない編集が届かなかった。 */
export function wrong(pressed: readonly Pressed[], sent: readonly string[]): string[] {
  return pressed.flatMap(({ id, owner, between }) => {
    const own = sent.filter((one) => one.endsWith(` ${id}`));
    const lost = own.length === 0 && owner === "edit" && !between;
    const fine = own.length <= 1 && own.every((one) => one === `${owner} ${id}`) && !lost;
    return fine ? [] : [`${id} (${owner}): ${own.join(", ")}`];
  });
}
