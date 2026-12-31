import { expect, test, vi } from "vitest";
import { view } from "../test/fixtures";
import { noteRecorded, noteRecording } from "../test/recordingScene";
import type { SongRecorded, View } from "../types";
import { layFirst } from "./layFirst";
import type { Delivery } from "./outbox";
import { layRequest, performRequest } from "./performing";
import { stopRequest } from "./recording";

const { document } = view();
const LIVE = { turn: 3, began: 0, clips: 0, knobs: 0 };
const recorded = (change: Partial<SongRecorded> = {}): SongRecorded => ({
  turn: 3,
  document,
  end: "asked",
  from: 0,
  to: 64,
  placed: 12,
  from_copies: 0,
  left_out: 0,
  knobs: 0,
  changed: true,
  revision: 5,
  ...change,
});

const answered = (change: Partial<View>): Delivery => ({
  sent: true,
  request: performRequest({ document }),
  outcome: { ok: true, view: view(change) },
  dropped: 0,
});
const refused: Delivery = {
  sent: true,
  request: performRequest({ document }),
  outcome: { ok: false, refusal: { kind: "not_recording", message: "nothing is being recorded" } },
  dropped: 0,
};
const leaving = (current: Partial<View>, delivery: Delivery, later: View | null = null) => {
  const send = vi.fn<Parameters<typeof layFirst>[1]>().mockResolvedValue(delivery);
  return { send, laid: layFirst(view(current), send, () => Promise.resolve(later)) };
};

test("leaving a document lays a performance that began, and sends nothing otherwise", async () => {
  const none = leaving({ song_recording: { turn: 3, clips: 0, knobs: 0 } }, refused);
  await expect(none.laid).resolves.toMatchObject({ problem: null });
  expect(none.send).not.toHaveBeenCalled();
  const one = leaving({ song_recording: LIVE }, answered({ revision: 5, dirty: true, song_recorded: recorded() }));
  await expect(one.laid).resolves.toMatchObject({ view: { revision: 5, dirty: true }, problem: null });
  expect(one.send).toHaveBeenCalledExactlyOnceWith(layRequest({ document }, LIVE));
});

test("a performance that could not be laid or ended is a problem; one that ended by itself just before is not", async () => {
  const failed = recorded({ changed: false, problem: "too many" });
  const { laid } = leaving({ song_recording: LIVE }, answered({ song_recorded: failed }));
  await expect(laid).resolves.toMatchObject({ problem: "演奏を曲に並べられませんでした: too many" });
  const ended = leaving({ song_recording: LIVE }, refused, view({ song_recorded: recorded() }));
  await expect(ended.laid).resolves.toMatchObject({ problem: null });
  const stuck = leaving({ song_recording: LIVE }, refused, view({ song_recording: LIVE }));
  const { problem } = await stuck.laid;
  expect(problem).toContain("終えられませんでした");
});

const NOTING = noteRecording({ notes: 3 });

/** 録っているノートを終える依頼に、`deliveries` を順に答える。 */
const leavingNotes = (deliveries: readonly Delivery[], later: View | null = null) => {
  const send = vi.fn<Parameters<typeof layFirst>[1]>();
  for (const delivery of deliveries) send.mockResolvedValueOnce(delivery);
  return { send, laid: layFirst(view({ note_recording: NOTING }), send, () => Promise.resolve(later)) };
};
const stopping = answered({ note_recording: { ...NOTING, stopping: true } });

test("notes being recorded are placed before leaving, without waiting for the boundary", async () => {
  const { send, laid } = leavingNotes([
    stopping,
    answered({ revision: 5, dirty: true, note_recorded: noteRecorded() }),
  ]);
  await expect(laid).resolves.toMatchObject({ view: { revision: 5, dirty: true }, problem: null });
  expect(send.mock.calls).toEqual([[stopRequest(NOTING)], [stopRequest(NOTING)]]);
  const atOnce = leavingNotes([answered({ note_recorded: noteRecorded() })]);
  await expect(atOnce.laid).resolves.toMatchObject({ problem: null });
  expect(atOnce.send).toHaveBeenCalledOnce();
});

test("nothing is asked for a recording into which nothing was played", async () => {
  const send = vi.fn<Parameters<typeof layFirst>[1]>();
  const waiting = view({ note_recording: noteRecording({ notes: 0 }) });
  await expect(layFirst(waiting, send, () => Promise.resolve(null))).resolves.toEqual({ view: waiting, problem: null });
  expect(send).not.toHaveBeenCalled();
});

test("notes that ended by themselves meanwhile are no problem; ones that could not end or be placed are", async () => {
  const ended = leavingNotes([stopping, refused], view({ note_recorded: noteRecorded() }));
  await expect(ended.laid).resolves.toMatchObject({ problem: null });
  const stuck = leavingNotes([refused], view({ note_recording: NOTING }));
  expect((await stuck.laid).problem).toContain("ノートの録音を終えられませんでした");
  const lost = noteRecorded({ scene: null, notes: 0, problem: "no such track", why: { name: "no_such_track", of: 9 } });
  const { problem } = await leavingNotes([answered({ note_recorded: lost })]).laid;
  expect(problem).toContain("弾いた音を、クリップに置けませんでした");
  expect(problem).not.toContain("no such track");
});
