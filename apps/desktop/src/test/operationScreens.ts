// 押して回るテスト (src/test/operations.test.tsx) が確かめる画面と、その作り方。始まりは、クリップと保存先のある、未保存の文書。
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { answering, askToClose, external } from "./appHarness";
import type { Mapping, Refusal } from "../types";
import { eqDevice } from "./deviceFixtures";
import { loaded, song } from "./samplerHarness";
import { bus, clip, FOLLOW, note, project, recoverable, track, view } from "./fixtures";

/** 始まりの状態。 */
export const STATE = view({
  project: project({
    tracks: [
      track({
        clips: [
          clip({
            name: "Riff",
            launch: { mode: "trigger", quantize: null, follow: FOLLOW },
            notes: [note({ id: 100, pitch: 48, start: 1 })],
          }),
          null,
        ],
        devices: [...track().devices, eqDevice()],
      }),
    ],
  }),
  path: "/Users/me/song.aoto",
  dirty: true,
  revision: 4,
});

/** トラックのパンへの割り当て。 */
const MAPPED: Mapping = {
  id: 90,
  source: { input: null, channel: 1, control: { cc: 10 } },
  target: { type: "track_mix", track: 10, param: "pan" },
  range: { from: -1, to: 1 },
};

const CONFLICT: Refusal = { kind: "conflict", message: "changed", found: { bytes: 12, sha256: "ab".repeat(32) } };

export const nameOf = (element: Element) => element.getAttribute("aria-label") ?? element.textContent;

/**
 * `selector` に当たって `matches` を満たす要素が出るのを待つ。ボタンを 1 つ押すたびに画面を作り直し、ここを何百回も通るので、
 * すべての要素の役割・名前・見え方を計算する `findByRole` は使わない (画面のボタンが増えるほど、1 回も回数も増える)。
 */
function shown(selector: string, what: string, matches: (element: Element) => boolean): Promise<Element> {
  const look = () => Array.from(document.querySelectorAll(selector)).find((element) => matches(element));
  // 操作のあと、もう出ていることが多い。
  const already = look();
  if (already !== undefined) return Promise.resolve(already);
  return waitFor(() => {
    const found = look();
    if (found === undefined) throw new Error(`「${what}」が出ていません`);
    return found;
  });
}
const button = (name: string) => shown("button", name, (element) => nameOf(element) === name);
const press = async (name: string) => {
  fireEvent.click(await button(name));
};
/** `title` を見出しに持つダイアログ。 */
const dialog = (title = "") => shown("[role=alertdialog]", title, (element) => element.textContent.includes(title));

/** 前の起動が残した作業の一覧を出す (この文書には、保存していない編集もある)。 */
async function leftBehind() {
  // 届いた表示が手順に伝わる (描いたあとの effect) まで待ってから、しるしを押す。
  act(() => {
    external({ recovery: [recoverable()], recovery_bytes: 100 }, { op: "show" });
  });
  await press("未保存の作業 1 件");
  await screen.findByRole("list", { name: "保存していない作業" });
}

/** 確かめる画面: 何かを開いた状態を作る。 */
export const SCREENS: Record<string, () => Promise<unknown>> = {
  "the session, the piano roll and the audio settings": async () => {
    await press("Bass シーン1 Riff");
    await press("音声の設定");
    await screen.findByRole("region", { name: "音声の設定" });
  },
  "the MIDI inputs": async () => {
    await press("音声の設定");
    await press("MIDI");
    await button("すべて使う");
  },
  "the MIDI mappings": async () => {
    act(() => {
      external({ project: { ...STATE.project, mappings: [MAPPED] } }, { op: "show" });
    });
    await press("音声の設定");
    await press("Map");
    await shown("li", "割り当て", (element) => element.textContent.includes("CC10"));
  },
  "the metronome settings": async () => {
    await press("メトロノームの設定");
    await button("カウントインの小節数を上げる");
  },
  "the follow action of a clip": async () => {
    await press("Bass シーン1 Riff");
    await press("フォローアクション");
    await button("フォローアクションの間隔を上げる");
  },
  "the device chain with an EQ open": async () => {
    await press("Bass のデバイスチェーン");
    await shown("section", "デバイスチェーン", (element) => nameOf(element) === "デバイスチェーン");
    await press("Bass 6 EQ");
  },
  "a sampler whose file is missing, with the list to choose from": async () => {
    act(() => {
      external({ project: song(), samples: [loaded(40, "missing")] }, { op: "show" });
    });
    await press("Bass のデバイスチェーン");
    await press("音を選ぶ…");
    await button("外す");
  },
  "a sampler whose file is damaged": async () => {
    act(() => {
      external({ project: song(), samples: [loaded(40, "damaged")] }, { op: "show" });
    });
    await press("Bass のデバイスチェーン");
    await button("確かめ直す");
  },
  "the audio files of the project": async () => {
    const files = [{ asset: 40, file: "a.wav", state: "missing", checked: "length" } as const];
    act(() => {
      external({ project: song(), asset_files: files }, { op: "show" });
    });
    await press("使えない音声ファイル 1 件");
    await dialog("音声ファイル");
  },
  "the routing of a track that sends to a return": async () => {
    const sends = [{ to: 20, level_db: -6, pre: false }];
    const routed = project({ tracks: [track({ sends, output: 21 }), bus("return"), bus("group", { id: 21 })] });
    act(() => {
      external({ project: routed }, { op: "show" });
    });
    await shown("button", "行き先", (element) => nameOf(element).startsWith("Bass の行き先")).then((row) =>
      fireEvent.click(row),
    );
    await shown("section", "行き先", (element) => nameOf(element) === "行き先");
  },
  "the question before removing a device": async () => {
    await press("Bass のデバイスチェーン");
    await press("Bass 6 EQ を消す");
    await dialog();
  },
  "the question before removing a track": async () => {
    await press("Bass を消す");
    await dialog();
  },
  "the shortcut list": async () => {
    await press("ショートカットの一覧");
    await dialog();
  },
  "the question before closing": async () => {
    askToClose();
    await dialog("保存していない変更があります");
  },
  "a save conflict": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    await press("Save");
    await dialog("ファイルが、ほかで書き換えられています");
  },
  "the question before reopening": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    await press("Save");
    await press("ディスクの版を開き直す");
    await button("編集を捨てて開き直す");
  },
  "a conflict that was refused again": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    await press("Save");
    await press("この版を置き換える");
    await button("この版を置き換える…");
  },
  "the question before replacing a newer version": async () => {
    answering((request) => (request.op === "save" ? CONFLICT : {}));
    await press("Save");
    await press("この版を置き換える");
    await press("この版を置き換える…");
    await button("新しい版を置き換える");
  },
  "work left by the previous run": async () => {
    await leftBehind();
  },
  "the question before discarding that work": async () => {
    await leftBehind();
    await press("song.aoto の作業を捨てる");
    await button("捨てる");
  },
  "the question before recovering over unsaved edits": async () => {
    await leftBehind();
    await press("song.aoto の作業を取り戻す");
    await button("いまの編集を捨てて取り戻す");
  },
  "the question before recovering onto a file that does not match": async () => {
    await leftBehind();
    answering((request) => (request.op === "recover" && request.force !== true ? CONFLICT : {}));
    await press("song.aoto の作業を取り戻す");
    await press("いまの編集を捨てて取り戻す");
    await button("ファイルが違っても取り戻す…");
  },
  "the question before giving up unsaved edits for that file": async () => {
    await leftBehind();
    answering((request) => (request.op === "recover" && request.force !== true ? CONFLICT : {}));
    await press("song.aoto の作業を取り戻す");
    await press("いまの編集を捨てて取り戻す");
    await press("ファイルが違っても取り戻す…");
    await button("それでも取り戻す");
  },
  "a close that stopped": async () => {
    answering({ kind: "rejected", message: "disk full" });
    askToClose();
    await press("保存");
    await dialog("閉じていません");
  },
};
