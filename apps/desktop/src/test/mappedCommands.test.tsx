// 割り当てたつまみ・パッドが送るコマンド (Rust の `Mapping::press` / `Mapping::set` が作ったもの) と、画面の部品が送るコマンドの突き合わせ。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MAPPED_COMMANDS, MAPPED_PLAYING, MAPPED_PROJECT } from "../../visual/scripts/mapped_commands";
import { OPERATIONS } from "../logic/keymap";
import { MAPPED_OPERATIONS } from "../logic/mapTargets";
import { renderApp, requests, serve } from "./appHarness";
import { playing, view } from "./fixtures";
import { summarize } from "./summary";

vi.mock(import("../api"));

/** 値の先 (送る値は、つまみの位置で決まる) と、画面に、押せる部品のない先。 */
const NO_BUTTON = new Set([
  "device_param",
  "track_mix",
  "send_level",
  "master_volume",
  "macro",
  "play_stop",
  "track_stop",
] as const satisfies readonly (keyof typeof MAPPED_OPERATIONS)[]);
const PRESSED = MAPPED_COMMANDS.filter(({ target }) => !new Set<string>(NO_BUTTON).has(target.type));

/** 画面の操作が送ると書いてあるコマンド。 */
const declared = new Map<string, readonly string[]>(
  OPERATIONS.map(({ id, produces }) => [id, "commands" in produces ? produces.commands : []]),
);

test.each(PRESSED)(
  "a pad mapped to $name sends exactly what the part on the screen sends",
  async ({ name, command }) => {
    serve(view({ project: summarize(MAPPED_PROJECT), ...playing(MAPPED_PLAYING.track, MAPPED_PLAYING.clip) }));
    const user = await renderApp();
    await screen.findByRole("button", { name: "音声の設定" });
    const parts = document.querySelectorAll<HTMLElement>(`[data-operation][data-map="${name}"]`);
    expect(parts).toHaveLength(1);
    await Promise.all(Array.from(parts, (part) => user.click(part)));
    expect(requests()).toHaveLength(1);
    expect(requests()).toMatchObject([{ op: "dispatch", command }]);
  },
);

test("every kind of target sends a command that its operation on the screen declares", () => {
  const wrong = MAPPED_COMMANDS.filter(
    ({ target, command }) => declared.get(MAPPED_OPERATIONS[target.type])?.includes(command.type) !== true,
  );
  expect(wrong).toEqual([]);
  const kinds = new Set<string>(MAPPED_COMMANDS.map(({ target }) => target.type));
  expect(Object.keys(MAPPED_OPERATIONS).filter((kind) => !kinds.has(kind))).toEqual([]);
});
