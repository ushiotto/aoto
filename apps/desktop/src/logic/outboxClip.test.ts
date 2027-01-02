// 依頼の列: 別のクリップの答えを待つあいだに開いたクリップの操作。前の答えに付いてくる中身は、前のクリップのもの。
import { expect, test, vi } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { project, view } from "../test/fixtures";
import { outboxApp } from "../test/outboxHarness";
import { slots, windowed } from "../test/summary";
import type { ClipId, View } from "../types";
import type { Courier } from "./courier";
import { clipsOf, clipSoundOf, soundClipIn, toggleClipLoop } from "./clips";
import { UNREAD, whyNot, type Outcome } from "./refusal";
import { believedOf, commandsRequest } from "./request";

const SONG = project({ tracks: [loops([audioClip({ id: 51 }), audioClip({ id: 52 })])], assets: [BREAK] });
/** `open` を開いているときの表示。 */
const at = (revision: number, open: ClipId): View =>
  windowed(view({ revision, sequence: String(revision), project: SONG }), open);
const ok = (revision: number, open: ClipId): Outcome => ({ ok: true, view: at(revision, open) });
const loop = (clip: ClipId, seen: View) => (base: View) => {
  const made = toggleClipLoop(clip, clipSoundOf(seen.project, soundClipIn(seen.project, clip)?.clip))(base.project);
  return made && commandsRequest([made], believedOf(base));
};
const gain = (value: number) => (base: View) =>
  soundClipIn(base.project, 52) &&
  commandsRequest(
    [{ type: "clip_set_sound", track: { id: 90 }, scene: { clip: 52 }, param: "gain_db", value }],
    believedOf(base),
  );
const fill = () => vi.fn<Courier["withClip"]>((base, clip) => Promise.resolve(windowed(base, clip)));

/** クリップ 52 の中身が、revision `revision` で変わった表示。中身は付いていない。 */
const cut = (revision: number, open: ClipId): View => {
  const now = at(revision, open);
  const tracks = now.project.tracks.map((own) => ({
    ...own,
    clips: slots(clipsOf(own).map((one) => one && { ...one, changed_at: one.id === 52 ? revision : 0 })),
  }));
  return { ...now, project: { ...now.project, tracks } };
};

test("an operation on a clip that has not changed is made from what was seen, without reading", async () => {
  const withClip = vi.fn<Courier["withClip"]>().mockResolvedValue(null);
  const { outbox, execute, answer, expectations } = outboxApp(withClip);
  void outbox.send(at(4, 51), loop(51, at(4, 51)));
  const second = outbox.send(at(4, 52), loop(52, at(4, 52)));
  await answer(ok(5, 51));
  await answer(ok(6, 52));
  await expect(second).resolves.toMatchObject({ sent: true, outcome: { ok: true } });
  expect(withClip).not.toHaveBeenCalled();
  expect(execute).toHaveBeenCalledTimes(2);
  expect(expectations()).toEqual([4, 5]);
});

test("an operation on the clip that was opened meanwhile is made from its own content, at the newest revision", async () => {
  const withClip = fill();
  const { outbox, execute, answer, expectations } = outboxApp(withClip);
  void outbox.send(at(4, 51), loop(51, at(4, 51)));
  const second = outbox.send(at(4, 52), loop(52, at(4, 52)));
  await answer({ ok: true, view: cut(5, 51) });
  await answer(ok(6, 52));
  await expect(second).resolves.toMatchObject({ sent: true, outcome: { ok: true } });
  expect(withClip.mock.calls.map(([base, clip]) => [base.revision, clip])).toEqual([[5, 52]]);
  expect(execute.mock.calls.map(([request]) => request)).toMatchObject([
    { command: { type: "clip_set_loop_enabled", scene: { clip: 51 }, enabled: true } },
    { command: { type: "clip_set_loop_enabled", scene: { clip: 52 }, enabled: true } },
  ]);
  expect(expectations()).toEqual([4, 5]);
});

test("a value that comes while the content is on its way takes the place of the one before it", async () => {
  const waiting: (() => void)[] = [];
  const withClip = vi.fn<Courier["withClip"]>(
    (base, clip) =>
      new Promise((resolve) => {
        waiting.push(() => {
          resolve(windowed(base, clip));
        });
      }),
  );
  const { outbox, execute, answer } = outboxApp(withClip);
  const what = { same: "clip 52 gain", touches: ["clip 52 gain"] };
  void outbox.send(at(4, 51), loop(51, at(4, 51)));
  const first = outbox.replace(at(4, 52), what, gain(-3));
  await answer({ ok: true, view: cut(5, 51) });
  await vi.waitFor(() => {
    expect(waiting).toHaveLength(1);
  });
  const newest = outbox.replace(at(4, 52), what, gain(-6));
  waiting.shift()?.();
  await expect(first).resolves.toEqual({ sent: false });
  await answer(ok(6, 52));
  await expect(newest).resolves.toMatchObject({ sent: true });
  expect(execute.mock.calls.map(([request]) => request).slice(1)).toMatchObject([{ command: { value: -6 } }]);
});

test("a clip whose content never comes sends nothing, and does not stop the ones behind it", async () => {
  const { outbox, execute, answer } = outboxApp(() => Promise.reject(new Error("gone")));
  void outbox.send(at(4, 51), loop(51, at(4, 51)));
  const lost = outbox.send(at(4, 52), loop(52, at(4, 52)));
  const behind = outbox.send(at(4, 52), (base) => commandsRequest([{ type: "undo" }], believedOf(base)));
  await answer({ ok: true, view: cut(5, 51) });
  await answer(ok(6, 51));
  // 黙って消えない: 送れなかったことを、画面が言う。
  await expect(lost).resolves.toEqual({ sent: false, why: "unread" });
  expect(whyNot(await lost)).toBe(UNREAD);
  await expect(behind).resolves.toMatchObject({ sent: true });
  expect(execute).toHaveBeenCalledTimes(2);
});
