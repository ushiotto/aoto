// 押して回るテスト (src/test/operations.test.tsx) の画面のうち、曲の画面。
import { screen } from "@testing-library/react";
import { press } from "./screenSteps";

export const SONG_SCREENS: Record<string, () => Promise<unknown>> = {
  "the song": async () => {
    await press("Song");
    await screen.findByRole("main", { name: "曲" });
  },
};
