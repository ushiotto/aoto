// 値の状態機械・送る列・合言葉をつないだ入口の性質: 出来事がどんな順に起きても、画面・最後に送った値・アプリの値がそろう。
import { expect, test, vi } from "vitest";
import { tick } from "../test/closeHarness";
import { editorWorld, type Refuse } from "../test/editorWorld";
import { view } from "../test/fixtures";
import { SATURATOR, TARGETS } from "../test/steps";
import { toggleBypass } from "./devices";
import { createEditor } from "./editor";
import type { Outbox } from "./outbox";
import { UNDO } from "./trackCommands";

/** 決まった種から、同じ並びの数 (0 以上 1 未満) を出す (mulberry32)。 */
function random(seed: number) {
  const state = { at: seed };
  return () => {
    state.at = Math.trunc(state.at + 0x6d_2b_79_f5);
    let mixed = Math.imul(state.at ^ (state.at >>> 15), 1 | state.at);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4_294_967_296;
  };
}

type World = ReturnType<typeof editorWorld>;
type Happening = () => void;
const RUNS = 400;
const EVENTS = 100;
/** 答えから状態機械までの、約束の連なりが進みきる回数。 */
const HOPS = 12;
const REFUSALS: readonly Refuse[] = ["rejected", "outcome_unknown"];
const times = (count: number, happening: Happening) => Array.from({ length: count }, () => happening);

/** 起きる出来事: 画面とアプリのもの (`calm`) と、断り・CLI の変更・Undo (`rough`)。 */
function happenings(world: World, next: () => number, quiet: boolean) {
  const pick = <T>(from: readonly T[], then: (picked: T) => void) => {
    for (const picked of from.slice(Math.floor(next() * from.length)).slice(0, 1)) then(picked);
  };
  const at = { grips: 0, x: 0, y: 0 };
  const grip = () => `g${at.grips}`;
  const grab = () => {
    if (world.screen.hand.drag !== null) return;
    at.grips += 1;
    pick(TARGETS, (target) => {
      world.grab(grip(), target, [at.x, at.y]);
    });
  };
  const move = () => {
    at.x += next() - 0.5;
    at.y += next() - 0.5;
    world.turn({ kind: "move", grip: grip(), pointer: [at.x, at.y], fine: next() < 0.2 });
  };
  const answer = () => {
    world.answer(null);
  };
  const hear = () => {
    world.hear(next());
  };
  const calm: readonly Happening[] = [
    ...times(3, grab),
    ...times(10, move),
    ...times(5, answer),
    ...times(4, hear),
    () => {
      world.turn({ kind: "release", grip: grip() });
    },
    () => {
      world.turn({ kind: "cancel", grip: grip() });
    },
    () => {
      pick(TARGETS, (target) => {
        world.nudge(target, next() < 0.5 ? 1 : -1);
      });
    },
    () => {
      pick(TARGETS, (target) => {
        world.reset(target);
      });
    },
    () => {
      world.press(toggleBypass(SATURATOR));
    },
    () => {
      // 保存の前提は、見ている表示だけ。答えを待つ編集があると断られるので、静かな並びでは、片付いてから。
      if (!world.busy() || (!quiet && next() < 0.2)) void world.save();
    },
    () => {
      world.execute();
    },
    () => {
      world.clock.ms += next() * 1500;
    },
  ];
  const rough: readonly Happening[] = [
    () => {
      pick(REFUSALS, (refuse) => {
        world.answer(refuse);
      });
    },
    () => {
      pick(TARGETS, ({ owner, params: [param] }) => {
        world.interrupt();
        if (param !== undefined) world.app.set(owner, param, 1 + Math.floor(next() * 3));
      });
    },
    () => {
      world.interrupt();
      world.app.unrelated();
    },
    () => {
      if (next() > 0.2) return;
      world.interrupt();
      world.app.pull(SATURATOR);
    },
    () => {
      world.press(UNDO);
    },
  ];
  return () => {
    pick(!quiet && next() < 0.1 ? rough : calm, (happening) => {
      happening();
    });
  };
}

/** 種 `seed` の並びで出来事を起こし、すべて片付けてから確かめる。`quiet` なら、断り・CLI の変更・Undo は起こさない。 */
async function play(seed: number, quiet: boolean) {
  const world = editorWorld();
  const happen = happenings(world, random(seed), quiet);
  for (let count = 0; count < EVENTS; count += 1) {
    world.clock.events += 1;
    happen();
    // oxlint-disable-next-line no-await-in-loop -- 出来事は 1 つずつ起こす (約束の続きは、次の出来事の前に進みきる)
    await tick(HOPS);
  }
  for (let count = 0; world.busy() && count < EVENTS; count += 1) {
    world.answer(null);
    // oxlint-disable-next-line no-await-in-loop -- 依頼は 1 つずつ答える
    await tick(HOPS);
    world.hear(0);
  }
  world.verify(quiet);
  return { seed, problems: world.problems, counts: world.counts() };
}

async function playAll(quiet: boolean) {
  const runs = await Promise.all(Array.from({ length: RUNS }, (_, at) => play(at + 1, quiet)));
  const broken = runs.flatMap(({ seed, problems }) =>
    problems.slice(0, 1).map((problem) => `seed ${seed}: ${problem}`),
  );
  const total = (name: "sent" | "refused" | "stale" | "merged" | "foreign") => {
    let sum = 0;
    for (const { counts } of runs) sum += counts[name];
    return sum;
  };
  return { broken, total };
}

test("whatever the order of events, the screen and the app agree once everything is answered", async () => {
  const { broken, total } = await playAll(false);
  expect(broken).toEqual([]);
  // 確かめたい場面が、実際に起きている。
  for (const name of ["sent", "refused", "stale", "merged", "foreign"] as const)
    expect(total(name), name).toBeGreaterThan(RUNS / 4);
});

test("without refusals or changes from elsewhere, the last value asked for is the one the app has", async () => {
  const { broken, total } = await playAll(true);
  expect(broken).toEqual([]);
  expect(total("merged")).toBeGreaterThan(RUNS);
  expect(total("stale") + total("refused")).toBe(0);
});

test("what is waited for alone hears that nothing was sent, also when there was nothing to do", async () => {
  const send = vi.fn<Outbox["send"]>(() => Promise.resolve({ sent: false }));
  const editor = createEditor({
    outbox: { send, replace: vi.fn<Outbox["replace"]>() },
    after: () => () => {},
    now: () => 0,
    changed: vi.fn<() => void>(),
  });
  const [passed, refused] = [vi.fn<() => void>(), vi.fn<() => void>()];
  editor.run(view(), { alone: () => null, passed, refused }, vi.fn<() => void>());
  await tick();
  expect([passed.mock.calls.length, refused.mock.calls.length]).toEqual([0, 1]);
});

test("what is waited for hears of a send only when a request really goes out", async () => {
  // 前の依頼が通って、変わっていた表示 `base` で、送る直前に作り直す。
  const base = view({ revision: 1 });
  const editor = createEditor({
    outbox: {
      send: (_, build) => (build(base), Promise.resolve({ sent: false })),
      replace: vi.fn<Outbox["replace"]>(),
    },
    after: () => () => {},
    now: () => 0,
    changed: vi.fn<() => void>(),
  });
  const tempo = { type: "tempo_set", bpm: 90 } as const;
  const steps = vi.fn<() => typeof tempo | null>(() => tempo).mockReturnValueOnce(null);
  const later = vi.fn<() => void>();
  const gone = vi.fn<() => void>();
  // 押したときには、することが無かった。送る直前には、ある。
  editor.run(view(), { steps, within: base, sent: later }, vi.fn<() => void>());
  // 押したときに見ていた相手が、送る直前には、もういない。
  editor.run(
    view(),
    { alone: () => ({ type: "track_rename", track: { id: 999 }, name: "gone" }), sent: gone },
    vi.fn<() => void>(),
  );
  await tick();
  expect([later.mock.calls, gone.mock.calls]).toEqual([[[base.project, tempo]], []]);
});
