// 音の読み込みが進んだ、というアプリからの知らせ。
import { act } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { AssetState, SampleState } from "../types";
import { advance, app } from "./appRole";

/** 音の読み込みが進んで、`samples` になった、とアプリが知らせてきた。`files` は、読んだファイルの状態。 */
export function tellSamples(samples: SampleState[], files: AssetState[] = []) {
  const since = app.current.sequence;
  const { document, sequence } = advance({ samples });
  act(() => {
    vi.mocked(api.onSamplesChanged).mock.lastCall?.[0]({ document, since, sequence, samples, files });
  });
}
