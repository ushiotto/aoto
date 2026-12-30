// 音を探す欄の状態: 打つ・答えが届く・索引とフォルダが変わる・やめる・開け閉めが、どんな順で起きても守ること。
import { expect, test } from "vitest";
import { bench, many, names, reportOf } from "../test/soundBench";
import { filterQuery, UNFILTERED } from "./soundFilter";
import { foundText } from "./sounds";

/** 同じ種からは、同じ並びの数 (0 以上 `below` 未満)。 */
function dice(seed: number) {
  let state = seed;
  return (below: number) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return Math.floor((state / 2 ** 32) * below);
  };
}
const WORDS = ["", "kick", "hat", "zzz"];
const FAILS = [null, null, "job_running", "cancelled"] as const;

const MONO = { ...UNFILTERED, channels: "mono" };

/** 欄 1 つと、起こせる出来事。 */
function stage(roll: (below: number) => number) {
  const app = bench([...many(700, "kick"), ...many(40, "hat")]);
  const { search, state } = app;
  const user = { words: "", filter: UNFILTERED, open: false, needed: 0 };
  let grown = 0;
  const grow = () => {
    grown += 1;
    app.becomes([...many(480 + 60 * roll(20), "kick"), ...many(grown, "hat")]);
  };
  const reply = async (early: boolean) => {
    if (app.asked.length > 0) await app.answer(early);
  };
  const turn = () => {
    user.open = !user.open;
    if (user.open) search.open();
    else search.close();
  };
  const events: (() => unknown)[] = [
    () => {
      user.words = WORDS[roll(WORDS.length)] ?? "";
      search.ask(user.words);
    },
    () => {
      user.filter = roll(2) === 0 ? UNFILTERED : MONO;
      search.narrow(user.filter);
    },
    () => reply(roll(2) === 0),
    () => reply(false),
    // 黙って変わる (続きを頼んで、はじめて分かる) か、知らせが来る。
    () => {
      grow();
      if (roll(2) === 0) search.again();
    },
    () => {
      grow();
      state.folder = `/s${String(grown)}`;
      search.heard(reportOf(state.folder));
    },
    () => {
      state.fails = FAILS[roll(FAILS.length)] ?? null;
    },
    () => {
      user.needed = roll(3) * 400;
      search.need(user.needed);
    },
    turn,
    app.begin,
    app.begin,
  ];
  return { app, user, events, turn };
}

/** 種 `seed` の並びで `steps` 個の出来事を起こし、すべて片づけてから確かめる。返すのは、守られなかったこと。 */
async function play(seed: number, steps: number): Promise<string[]> {
  const roll = dice(seed);
  const { app, user, events, turn } = stage(roll);
  const problems: string[] = [];
  const holds = (what: string, held: boolean) => {
    if (!held) problems.push(`seed ${String(seed)}: ${what}`);
  };
  const always = () => {
    const list = app.list();
    const { channels } = filterQuery(user.filter);
    const fits = (name: string) => name.includes(user.words) && (channels === undefined || name.includes("1"));
    holds("欄の言葉と絞り方の一覧", list.words === user.words && names(list).every((name) => fits(name)));
    holds("頼むのは 1 つずつ", app.asked.length < 2);
    const forgotten = app.asked.filter(
      ({ request, job }) =>
        app.begun.has(job) && ((request.words ?? "") !== user.words || request.channels !== channels),
    );
    holds(
      "言葉の消えた検索は、やめてある",
      forgotten.every(({ job }) => app.cancelled.includes(job)),
    );
    holds("やめるのは、仕事 1 つに 1 度", new Set(app.cancelled).size === app.cancelled.length);
    const text = foundText(list, false) ?? "";
    holds("無いと言うのは、探し終えてから", !text.includes("ありません") || list.state === "settled");
  };
  for (let step = 0; step < steps; step += 1) {
    const before = app.log.length;
    // oxlint-disable-next-line no-await-in-loop -- 出来事は、1 つずつ起こす
    await events[roll(events.length)]?.();
    holds("閉じた欄は、頼まない", user.open || app.log.length === before);
    always();
  }

  // 邪魔がなくなり、変わったことが知らされる。
  app.state.fails = null;
  if (!user.open) turn();
  app.search.again();
  await app.answerAll();
  always();
  const list = app.list();
  const all = app.found(user.words, filterQuery(user.filter).channels);
  holds("落ち着く", app.asked.length === 0 && list.state === "settled");
  holds("いまのフォルダ", list.report?.folders[0]?.path === app.state.folder);
  holds("いまの索引", names(list).join("\n") === all.slice(0, list.sounds.length).join("\n"));
  holds("足りている", list.matched === all.length && list.sounds.length >= Math.min(user.needed, all.length));
  return problems;
}

test("in whatever order things happen, the list belongs to the words in the field, and the asking ends", async () => {
  const problems = await Promise.all(Array.from({ length: 300 }, (_, seed) => play(seed + 1, 40)));
  expect(problems.flat()).toEqual([]);
});
