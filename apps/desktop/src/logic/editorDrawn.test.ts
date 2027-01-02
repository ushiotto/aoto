// 操作の入口 (src/logic/editor.ts) が、することがあるかも、送る値も、押したときに描かれていたもので決めること。
import { expect, test, vi } from "vitest";
import { START } from "../test/editorApp";
import { clip, note, project, track, view } from "../test/fixtures";
import { SATURATOR, stepIn, steppedIn } from "../test/steps";
import type { Project } from "../types";
import type { IntentCommand } from "./action";
import { knownClips } from "./clips";
import { createEditor } from "./editor";
import { withValues } from "./knobs";
import type { Outbox } from "./outbox";

const song = (...ids: number[]) =>
  project({ tracks: [track({ clips: [clip({ id: 50, notes: ids.map((id) => note({ id })) })] })] });
/** はじめのクリップに音があれば、それを消す。 */
const removeFirst = ({ tracks: [first] }: Project): IntentCommand | null =>
  first && knownClips(first).some((own) => own !== null && "notes" in own && own.notes > 0)
    ? { type: "note_remove", track: { id: 10 }, scene: { clip: 50 }, note: { id: 1 } }
    : null;

/** 送る口に渡ったものを、押したときの表示そのままで作る入口。 */
function pressing() {
  const send = vi.fn<Outbox["send"]>(() => Promise.resolve({ sent: false }));
  const replace = vi.fn<Outbox["replace"]>(() => Promise.resolve({ sent: false }));
  const editor = createEditor({
    outbox: { send, replace },
    after: () => () => {},
    now: () => 0,
    changed: vi.fn<() => void>(),
  });
  return { editor, send, replace };
}

test("what there is to do is decided by what was drawn, not by a newer view that is not drawn yet", () => {
  const { editor, send } = pressing();
  const drawn = view({ project: song(1) });
  editor.heard(view({ project: song(), revision: 1, sequence: "1" }));
  editor.run(drawn, removeFirst, vi.fn<() => void>());
  // 押したときにはあったので、もう無ければ「送っていない」と言う (「することが無い」とは言わない)。
  expect(send.mock.calls[0]?.[1](view({ project: song() }))).toBeNull();
});

test("a value stepped on a kept picture starts from the value that is drawn, and is asked for that state alone", () => {
  const { editor, replace } = pressing();
  const raised = steppedIn(START.project, SATURATOR, "sat_drive_db", 1);
  const newer = {
    ...START,
    revision: 1,
    sequence: "1",
    project: withValues(START.project, [{ owner: SATURATOR, values: [{ param: "sat_drive_db", value: 20 }] }]),
  };
  editor.heard(newer);
  editor.run(START, stepIn(START.project, SATURATOR, "sat_drive_db", 1), vi.fn<() => void>(), true);
  expect(replace.mock.calls[0]?.[3]).toBe(true);
  expect(replace.mock.calls[0]?.[2](START)).toMatchObject({ command: raised });
});
