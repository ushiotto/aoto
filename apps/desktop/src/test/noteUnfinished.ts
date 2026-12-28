// 途中のもの (src/test/unfinishedCases.ts) のうち、ピアノロールのもの。ノートか、クリップに付いている。
import { fireEvent, screen } from "@testing-library/react";
import { vi } from "vitest";
import type { Clip, Project } from "../types";
import { holdNextAnswer } from "./appHarness";
import { CHAIN, down, move, settled, up } from "./chainHarness";
import { clip, note, project, track } from "./fixtures";
import type { Unfinished } from "./unfinishedCases";

const RIFF = clip({ name: "Riff", notes: [note({ id: 100, pitch: 48, start: 1 })] });
const having = (riff: Clip | null): Project =>
  project({ tracks: [track({ devices: [...CHAIN], clips: [riff, null] }), track({ id: 11, name: "Drums" })] });
const SONG = having(RIFF);
const riff = () => screen.getByRole("button", { name: /拍目のノート/u });
async function openRiff() {
  fireEvent.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  await settled();
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
}

export const NOTE_CASES: Unfinished[] = [
  {
    what: "a note being dragged",
    owner: "hooks/useLineDrag.ts",
    begin: async () => {
      await openRiff();
      down(riff(), 10, 10);
      move(riff(), 60, 40);
      return () => {
        up(riff(), 60, 40);
      };
    },
    trace: ".note.dragging",
    from: SONG,
    gone: having({ ...RIFF, notes: [] }),
  },
  {
    what: "a copy of a note let go and not yet answered",
    owner: "hooks/useNoteCopying.ts",
    begin: async () => {
      await openRiff();
      const deliver = holdNextAnswer();
      down(riff(), 10, 10);
      move(riff(), 90, 40, { altKey: true });
      up(riff(), 90, 40, { altKey: true });
      await settled();
      return deliver;
    },
    trace: ".note.copying",
    from: SONG,
    gone: having(null),
  },
  {
    what: "a chosen note",
    owner: "hooks/useNoteChoice.ts",
    begin: async () => {
      await openRiff();
      fireEvent.click(riff(), { detail: 0 });
      return () => {
        fireEvent.keyDown(document.querySelector(".roll") ?? document.body, { key: "Delete" });
      };
    },
    trace: ".note.chosen",
    from: SONG,
    gone: having({ ...RIFF, notes: [] }),
  },
];
