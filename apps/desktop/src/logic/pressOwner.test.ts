import { expect, test, vi } from "vitest";
import { createPressOwner, endedText, type Picker, type PressOwner } from "./pressOwner";

const PAN = "track_mix/id:10/pan";
const nothing = () => {};
const nextTurn = async () => {
  await Promise.resolve();
  await Promise.resolve();
};
/** 待ちのやめ方を、答えるまで待たせる。 */
function set() {
  const owner = createPressOwner();
  const asked: string[] = [];
  let answer = nothing;
  owner.connect((whose) => {
    asked.push(whose);
    return new Promise((resolve) => {
      answer = resolve;
    });
  });
  const answered = async (left: number | null) => {
    owner.waiting(left);
    answer();
    await Promise.resolve();
  };
  /** 1 度押して放したら、だれに届くか。 */
  const goesTo = (): Picker | "edit" | "nobody" => {
    const press = owner.press(PAN);
    return press.taken ? (owner.choice(press)?.by ?? "nobody") : "edit";
  };
  return { owner, asked, answered, goesTo };
}

test("a press belongs to one: the part, the Map or MIDI", () => {
  const { owner, goesTo } = set();
  expect(goesTo()).toBe("edit");
  owner.startMap({ kind: "lfo", lfo: 30 });
  // まだ選べない部品は、いつもどおり動く。
  expect(goesTo()).toBe("edit");
  owner.offer(new Set([PAN]));
  expect(goesTo()).toBe("lfo");
  owner.startMidi();
  expect([goesTo(), endedText(owner.now(), "midi"), endedText(owner.now(), "lfo")]).toEqual([
    "midi",
    "LFO の Map は終えた。",
    "",
  ]);
  expect(owner.press(null).taken).toBe(false);
});

test("the Map begins only after MIDI has answered; until then a press goes to nobody", async () => {
  const { owner, asked, answered, goesTo } = set();
  owner.waiting(4);
  expect(goesTo()).toBe("midi");
  owner.startMap({ kind: "lfo", lfo: 30 });
  owner.offer(new Set([PAN]));
  expect([asked, goesTo()]).toEqual([["any"], "nobody"]);
  // 遅れて届いた、この画面の待ちの番号では、まだ決めない。
  owner.waiting(5);
  expect(goesTo()).toBe("nobody");
  await answered(null);
  owner.offer(new Set([PAN]));
  expect([goesTo(), endedText(owner.now(), "lfo")]).toEqual(["lfo", "MIDI の割り当ては終えた。"]);
});

test("a refused stop leaves MIDI on", async () => {
  const { owner, answered, goesTo } = set();
  owner.waiting(4);
  owner.startMap({ kind: "lfo", lfo: 30 });
  await answered(4);
  expect([goesTo(), owner.now().mode]).toEqual(["midi", { kind: "midi", number: 4, started: false }]);
});

test("a wait that the CLI begins takes over the Map, and its end gives the parts back", () => {
  const { owner, goesTo } = set();
  owner.startMap({ kind: "lfo", lfo: 30 });
  owner.waiting(1);
  expect([goesTo(), endedText(owner.now(), "midi")]).toEqual(["midi", "LFO の Map は終えた。"]);
  owner.waiting(null);
  expect(goesTo()).toBe("edit");
});

test("what the screen began goes on after each mapping, until its panel closes", async () => {
  const { owner, asked, answered, goesTo } = set();
  const close = owner.showPanel();
  owner.startMidi();
  owner.waiting(1);
  owner.waiting(null);
  expect(goesTo()).toBe("midi");
  close();
  expect([asked, goesTo()]).toEqual([["own"], "nobody"]);
  await answered(null);
  expect([goesTo(), owner.now().panel]).toEqual(["edit", false]);
});

test("a stop, or an LFO that is gone, while MIDI still answers takes the Map back", async () => {
  const takes = [
    (owner: PressOwner) => {
      owner.stop();
    },
    (owner: PressOwner) => {
      owner.leaveMap("lfo");
    },
  ];
  for (const take of takes) {
    const { owner, answered, goesTo } = set();
    owner.waiting(1);
    owner.startMap({ kind: "lfo", lfo: 30 });
    take(owner);
    // oxlint-disable-next-line no-await-in-loop -- 1 つずつ確かめる
    await answered(null);
    expect(goesTo()).toBe("edit");
  }
});

test("a late answer does not undo what was begun after the question", async () => {
  const { owner, answered, goesTo } = set();
  owner.waiting(1);
  owner.stop();
  owner.startMidi();
  await answered(null);
  expect(goesTo()).toBe("midi");
});

test("a stop that throws gives the parts back to whoever the state says", async () => {
  const lost = [
    () => Promise.reject(new Error("lost")),
    () => {
      throw new Error("lost");
    },
  ];
  const after = lost.map(async (stop) => {
    const owner = createPressOwner();
    owner.connect(stop);
    owner.waiting(4);
    owner.startMap({ kind: "lfo", lfo: 30 });
    await nextTurn();
    // まだ待っている。知らせが来れば、部品に戻る。
    const { kind } = owner.now().mode;
    owner.waiting(null);
    const back = owner.now().mode.kind;
    // もう待っていないと分かっていれば、頼まれた Map を始める。
    owner.startMidi();
    owner.startMap({ kind: "lfo", lfo: 30 });
    await nextTurn();
    return [kind, back, owner.now().mode.kind];
  });
  expect(await Promise.all(after)).toEqual([
    ["midi", "edit", "lfo"],
    ["midi", "edit", "lfo"],
  ]);
});

test("a press belongs to nobody else when its owner went away meanwhile", () => {
  const { owner } = set();
  owner.startMap({ kind: "lfo", lfo: 30 });
  owner.offer(new Set([PAN]));
  const press = owner.press(PAN);
  owner.stop();
  expect([press.taken, owner.choice(press), owner.holds(press, PAN)]).toEqual([true, null, false]);
  const free = owner.press(PAN);
  expect(owner.holds(free, PAN)).toBe(true);
  owner.startMidi();
  expect(owner.holds(free, PAN)).toBe(false);
});

test("listeners hear every change until they leave, and disconnecting starts over", () => {
  const owner = createPressOwner();
  const heard = vi.fn<() => void>();
  const leave = owner.subscribe(heard);
  const off = owner.connect(() => Promise.resolve());
  owner.startMidi();
  off();
  expect([heard.mock.calls.length, owner.now().mode]).toEqual([2, { kind: "edit" }]);
  leave();
  owner.startMidi();
  expect(heard).toHaveBeenCalledTimes(2);
});

test("the Map of a macro and that of an LFO end each other, and only their own end them", () => {
  const { owner, goesTo } = set();
  const macro = { kind: "macro", macro: 90 } as const;
  owner.startMap({ kind: "lfo", lfo: 30 });
  owner.startMap(macro);
  owner.offer(new Set([PAN]));
  expect([goesTo(), endedText(owner.now(), "macro")]).toEqual(["macro", "LFO の Map は終えた。"]);
  // LFO の欄が閉じても、マクロの Map は続く。
  owner.leaveMap("lfo");
  expect(goesTo()).toBe("macro");
  // 別のマクロに替えても、終わったことわりは出ない。選べる部品は、選び直し。
  owner.startMap({ kind: "macro", macro: 91 });
  expect([goesTo(), endedText(owner.now(), "macro")]).toEqual(["edit", ""]);
  owner.startMidi();
  expect(endedText(owner.now(), "midi")).toBe("マクロの Map は終えた。");
  owner.startMap(macro);
  owner.leaveMap("macro");
  expect(goesTo()).toBe("nobody");
});
