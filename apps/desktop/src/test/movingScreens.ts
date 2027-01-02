// アプリ役から、線が動かしている値を届ける。
import { act, waitFor } from "@testing-library/react";
import { expect, vi } from "vitest";
import * as api from "../api";
import type { MovingChange } from "../types";

/** アプリから、線が動かしている値が届く。 */
export async function tellMoving(change: MovingChange) {
  await waitFor(() => {
    expect(api.wantMoving).toHaveBeenCalled();
  });
  act(() => vi.mocked(api.onMoving).mock.lastCall?.[0](change));
}
