import { expect, test } from "vitest";
import { eqDevice, saturatorDevice } from "../test/deviceFixtures";
import { at, DRIVE, drive, GAIN, HANDLE, OUTPUT, passed, refused, stage } from "../test/handStage";
import { EMPTY_HAND, step, withHand } from "./hand";

test("pressing sends nothing; a move that changes the value sends it and shows it at once", () => {
  const { press, move, shown, values, state } = stage();
  press("a", DRIVE);
  move("a", 0);
  expect(values()).toEqual([]);
  move("a", 0.25);
  expect(values()).toEqual([[12]]);
  expect(state.sent[0]).toMatchObject({
    grip: "a",
    commands: [{ track: { id: 10 }, device: { id: 1007 }, value: 12 }],
  });
  expect(shown(1007, "sat_drive_db")).toBe(12);
});

test("a waiting value is where the next gesture starts, on whatever set of axes", () => {
  const { press, move, release, shown, values } = stage();
  press("a", GAIN);
  move("a", 0.25);
  release("a");
  press("b", HANDLE);
  move("b", 1 / 3, 0);
  expect(values()).toEqual([[12], [5000, 12]]);
  expect(shown(1006, "eq_bell1_db")).toBe(12);
});

test("only one thing is held, and events of a drag that is over are ignored", () => {
  const { press, move, release, values, state } = stage();
  press("a", DRIVE);
  press("b", OUTPUT);
  expect(state.hand.drag?.grip).toBe("a");
  release("b");
  move("b", 0.5);
  expect(state.hand.drag?.grip).toBe("a");
  release("a");
  move("a", 0.5);
  expect(values()).toEqual([]);
});

test("cancel goes back to the value on the screen when it was grabbed, or sends nothing if it is there", () => {
  const { on, press, move, values, state } = stage();
  press("a", DRIVE);
  move("a", 0.25);
  on({ kind: "cancel", grip: "a" });
  expect(values()).toEqual([[12], [0]]);
  expect(state.sent.map(({ grip }) => grip)).toEqual(["a", "a"]);
  press("b", DRIVE);
  on({ kind: "cancel", grip: "b" });
  expect(values()).toHaveLength(2);
  expect(state.hand.drag).toBeNull();
});

test("our own answer keeps the drag; a change from elsewhere ends it, even back to a value already sent", () => {
  const { on, press, move, answer, shown, values, state } = stage();
  press("a", DRIVE);
  move("a", 0.05);
  answer(0, passed(at(2, drive(2.4))));
  expect(state.hand.drag).not.toBeNull();
  expect(state.hand.edits).toEqual([]);
  on({ kind: "foreign", view: at(3, drive(0)) });
  expect(state.hand.drag).toBeNull();
  expect(shown(1007, "sat_drive_db")).toBe(0);
  move("a", 0.25);
  expect(values()).toHaveLength(1);
});

test("a change from elsewhere while an answer is pending ends the drag, whatever the value", () => {
  for (const db of [0, 2.4, 30]) {
    const { on, press, move, shown, state } = stage();
    press("a", DRIVE);
    move("a", 0.05);
    on({ kind: "foreign", view: at(3, drive(db)) });
    expect(state.hand).toMatchObject({ drag: null, edits: [] });
    expect(shown(1007, "sat_drive_db")).toBe(db);
  }
});

test("a change of something else, a save, or an older view does not end a resting drag", () => {
  const { on, press, state } = stage();
  press("a", DRIVE);
  on({ kind: "foreign", view: at(2, [eqDevice({ eq_bell1_db: 3 }), saturatorDevice()]) });
  on({ kind: "foreign", view: at(2, drive(0), { sequence: "3" }) });
  on({ kind: "foreign", view: at(1, drive(30)) });
  expect(state.hand.drag?.grip).toBe("a");
});

test("a save heard from elsewhere does not forget a value that is waiting", () => {
  const { on, press, move, release, shown } = stage();
  press("a", DRIVE);
  move("a", 0.25);
  release("a");
  on({ kind: "foreign", view: at(1, drive(0), { sequence: "2" }) });
  expect(shown(1007, "sat_drive_db")).toBe(12);
});

test("our own undo ends a resting drag, but not one with a newer value on its way", () => {
  const resting = stage();
  resting.press("a", DRIVE);
  resting.move("a", 0.05);
  resting.answer(0, passed(at(2, drive(2.4))));
  resting.on({ kind: "delivered", edit: null, delivery: passed(at(3, drive(0))) });
  expect(resting.state.hand.drag).toBeNull();

  const moving = stage();
  moving.press("a", DRIVE);
  moving.move("a", 0.05);
  moving.answer(0, passed(at(2, drive(2.4))));
  moving.move("a", 0.25);
  moving.on({ kind: "delivered", edit: null, delivery: passed(at(3, drive(0))) });
  expect(moving.state.hand.drag).not.toBeNull();
  expect(moving.shown(1007, "sat_drive_db")).toBe(12);
});

test("a refusal gives up the value and everything that started from it, and nothing else", () => {
  const { press, move, release, answer, shown, state } = stage();
  press("a", GAIN);
  move("a", 0.25);
  release("a");
  press("b", HANDLE);
  move("b", 1 / 3, 0);
  release("b");
  press("c", DRIVE);
  move("c", 0.25);
  answer(0, refused("rejected"));
  expect(state.hand.edits.map(({ owner }) => owner)).toEqual([1007]);
  expect(state.hand.drag?.grip).toBe("c");
  expect(shown(1006, "eq_bell1_db")).toBe(0);
  expect(shown(1006, "eq_bell1_hz")).toBe(500);
  answer(2, refused("rejected"));
  expect(state.hand).toMatchObject({ drag: null, edits: [] });
});

test("a refusal that reloads, of any of our requests, gives up everything", () => {
  const { on, press, move, release, state } = stage();
  press("a", GAIN);
  move("a", 0.25);
  release("a");
  press("b", DRIVE);
  on({ kind: "delivered", edit: null, delivery: refused("rejected") });
  expect(state.hand.edits).toHaveLength(1);
  on({ kind: "delivered", edit: null, delivery: refused("stale") });
  expect(state.hand).toMatchObject({ drag: null, edits: [] });
});

test("a value that was replaced before it was sent is no longer waiting", () => {
  const { press, move, answer, shown, state } = stage();
  press("a", DRIVE);
  move("a", 0.05);
  move("a", 0.25);
  answer(0, { sent: false });
  expect(state.hand.edits).toHaveLength(1);
  expect(shown(1007, "sat_drive_db")).toBe(12);
});

test("a device that goes away, or another document, takes its values with it", () => {
  const { on, press, move, state } = stage();
  press("a", DRIVE);
  move("a", 0.25);
  on({ kind: "delivered", edit: null, delivery: passed(at(2, [eqDevice()])) });
  expect(state.hand).toMatchObject({ drag: null, edits: [] });
  press("b", GAIN);
  move("b", 0.25);
  on({ kind: "foreign", view: at(1, drive(0), { document: "00000000000000a1.1", sequence: "9" }) });
  expect(state.hand).toMatchObject({ drag: null, edits: [] });
});

test("another document ends everything, even at the same revision and with the same values", () => {
  const { on, press, move, state } = stage();
  press("a", DRIVE);
  move("a", 0.25);
  on({ kind: "foreign", view: at(1, drive(0), { document: "00000000000000a1.1", sequence: "2" }) });
  expect(state.hand).toMatchObject({ drag: null, edits: [] });
});

test("a value set while the same dial is held wins, and ends the drag; another dial does not", () => {
  const { on, press, move, shown, state } = stage();
  press("a", DRIVE);
  move("a", 0.25);
  on({ kind: "set", held: { owner: 1007, sound: null }, values: [{ param: "sat_output_db", value: 1 }] });
  expect(state.hand.drag?.grip).toBe("a");
  on({ kind: "set", held: { owner: 1007, sound: null }, values: [{ param: "sat_drive_db", value: 0 }] });
  expect(state.hand.drag).toBeNull();
  expect(shown(1007, "sat_drive_db")).toBe(0);
  expect(state.sent.at(-1)?.grip).toBeNull();
});

test("an answer to a read that is newer than what is known counts as a change from elsewhere, an older one does not", () => {
  const { on, press, state, shown } = stage();
  press("a", DRIVE);
  on({ kind: "opened", view: at(0, drive(9)) });
  expect([state.hand.drag?.grip, shown(1007, "sat_drive_db")]).toEqual(["a", 0]);
  on({ kind: "opened", view: at(5, drive(9)) });
  expect([state.hand.drag, shown(1007, "sat_drive_db")]).toEqual([null, 9]);
});

test("without a view, or for a device that is not there, nothing happens", () => {
  expect(
    step(EMPTY_HAND, {
      kind: "press",
      grip: "a",
      held: { owner: DRIVE.owner, sound: null },
      params: DRIVE.params,
      pointer: [0],
    }).hand,
  ).toBe(EMPTY_HAND);
  const { on, state } = stage();
  on({ kind: "set", held: { owner: 999, sound: null }, values: [{ param: "gain_db", value: 1 }] });
  expect(state).toMatchObject({ sent: [], hand: { edits: [], drag: null } });
});

test("nothing held leaves the project as it is", () => {
  const { project: song } = at(1);
  expect(withHand(EMPTY_HAND, song)).toBe(song);
});
