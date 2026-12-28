// 見つけた音を、一覧から運ぶ手つき。
import { screen } from "@testing-library/react";
import type { Clip } from "../types";
import { down } from "./chainHarness";
import { clip, project, track } from "./fixtures";
import { over, release, slot } from "./moveHarness";
import { samplerDevice } from "./samplerFixture";

/** サンプラーのトラック、ほかの音源のトラック、`voice` のクリップを持つオーディオトラック。 */
export const songWith = (voice: (Clip | null)[]) =>
  project({
    tracks: [
      track({ id: 10, name: "Kit", devices: [samplerDevice(null)], clips: [clip({ id: 40, name: "Beat" }), null] }),
      track({ id: 11, name: "Bass", clips: [null, null] }),
      track({ id: 12, name: "Voice", role: "audio", devices: [], clips: voice }),
    ],
  });
export const SONG = songWith([null, clip({ id: 41, name: "Take" })]);

export const soundRowOf = (name: RegExp) => screen.getByRole("option", { name });

/** 一覧の `name` を掴んで、スロット `to` の上まで運んだところ。戻り値は、そこで離す。 */
export function carrySound(name: RegExp, to: string | null): () => void {
  const row = soundRowOf(name);
  down(row, 10, 10);
  over(row, to === null ? null : slot(to));
  return () => {
    release(row);
  };
}
