// 見つけた音を、一覧から運ぶ手つき。
import { screen } from "@testing-library/react";
import { down } from "./chainHarness";
import { over, release, slot } from "./moveHarness";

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
