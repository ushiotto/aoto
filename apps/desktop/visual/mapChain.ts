// 機能地図 (docs/feature-map.md) の、デバイスチェーンの欄の行。種類ごとに、つまみをすべて動かして回る。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import { drag, pastNext, removeGestures, renameChain, typeIn } from "./mapActs";
import { keyRows, type Gesture } from "./mapKeys";
import { SLICE, type Survey } from "./mapParts";
import { presetSurveys } from "./mapPresets";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Script } from "./stage";

/** 数のつまみ: 左右にドラッグ、打ち込み、既定値に戻す。 */
const dialGestures = (dial: Locator): Gesture[] => [
  { gesture: "左右にドラッグ", act: drag(dial, 30, 0) },
  {
    gesture: "ダブルクリックか Enter で入力、Enter",
    act: async (page) => {
      await dial.dblclick();
      const box = page.getByRole("textbox", { name: /の新しい値$/u });
      // 書き換えなければ、何も送らない。
      await box.fill((await box.inputValue()) === "1" ? "0" : "1");
      await page.keyboard.press("Enter");
    },
  },
  { gesture: "⌥ クリック", act: () => dial.click({ modifiers: ["Alt"] }) },
];

/** EQ のハンドル。 */
const handleGestures = (handle: Locator): Gesture[] => [
  { gesture: "ドラッグ", act: drag(handle, 12, -12) },
  { gesture: "⌥ を押してドラッグ", act: drag(handle, 0, -12, "Alt") },
  {
    gesture: "ホイール",
    act: async (page) => {
      await handle.hover();
      await page.mouse.wheel(0, -100);
      // ホイールの知らせは、少し遅れて届く。
      await expect.poll(() => page.evaluate(() => window.aotoStage?.received.length ?? 0)).toBeGreaterThan(0);
    },
  },
];

async function gesturesOf(element: Locator, role: string): Promise<Gesture[]> {
  const classes = await element.evaluate((node) => Array.from(node.classList));
  if (classes.includes("dial")) return dialGestures(element);
  if (classes.includes("eq-handle")) return handleGestures(element);
  if (classes.includes("wave-handle")) return [{ gesture: "左右にドラッグ", act: drag(element, 12, 0) }];
  // 押せないときは、わけを言うだけ。
  if ((await element.getAttribute("aria-disabled")) === "true")
    return [{ gesture: "クリック (いまは押せない)", act: () => element.click({ force: true }) }];
  if (["device-remove", "rack-remove", "chain-remove"].some((name) => classes.includes(name)))
    return removeGestures(element);
  if (["chain-name", "macro-name"].some((name) => classes.includes(name)))
    return [{ gesture: "クリックして入力、Enter", act: renameChain(element) }];
  // ラックは、うしろの行をまとめて越えて、いちばんうしろまで。
  if (classes.includes("rack-grip")) return [{ gesture: "上下にドラッグ", act: drag(element, 0, 900) }];
  if (classes.includes("device-grip")) return [{ gesture: "上下にドラッグ", act: pastNext(element) }];
  if (classes.includes("range")) return [{ gesture: "入力して Enter", act: typeIn(element) }];
  if (role === "combobox") {
    // 次のもの。マクロの先の一覧は、はじめのものが、もう先なので、最後のもの。
    const other = await element.evaluate((node) => {
      if (!(node instanceof HTMLSelectElement)) return 0;
      return node.className === "macro-pick" ? node.options.length - 1 : (node.selectedIndex + 1) % node.options.length;
    });
    return [{ gesture: "選択", act: () => element.selectOption({ index: other }) }];
  }
  return [{ gesture: "クリック", act: () => element.click() }];
}

export const PANEL = "section.chain";
/** ラックの境を越えるキー。ラックのある台本で調べる (visual/mapRacks.ts)。 */
export const CROSS = "⇧⌘↑ / ⇧⌘↓";

/** 欄を開き、`index` 番めのデバイスのつまみを出す。 */
async function openDevice(page: Page, state: Script, index: number) {
  await open(page, state, { lenient: true });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.locator(".device-name").nth(index).click();
}

/**
 * `opened` で開いた画面の、`selector` に当たる部品を、1 つずつ操作する調査。押すと画面が変わって、ほかの部品を操作できなくなる
 * ものは、`size` を 1 にする (1 つごとに開き直す)。
 */
/** マクロの先の名前 (`… マクロ 1 Push から 4 Filter Cutoff を外す` の `4 Filter Cutoff`)。 */
const MACRO_TARGET = /(?<= マクロ .+ (?:から|のときの|の)) \d+ .+?(?= を外す$| の向きを逆にする$|$)/u;

export const controlSurvey = (
  id: string,
  opened: (page: Page) => Promise<void>,
  selector: string,
  size = SLICE,
): Survey => ({
  id,
  size,
  items: async (page) => {
    await opened(page);
    const found = page.locator(selector);
    return Array.from({ length: await found.count() }, (_, index) => async () => {
      const element = found.nth(index);
      const described = await describeControl(element);
      const control = { ...described, name: described.name.replace(MACRO_TARGET, " <target>") };
      const rows: Row[] = [];
      for (const { gesture, act } of await gesturesOf(element, control.role)) {
        await takeReceived(page);
        await act(page);
        rows.push({ ...control, gesture, sends: sendsOf(await takeReceived(page)) });
      }
      return rows;
    });
  },
});

/** 行き先の欄を開く。 */
async function openRouting(page: Page, state: Script) {
  await open(page, state, { lenient: true });
  await page.getByRole("button", { name: /^<track> の行き先:/u }).click();
}

/** 音の行き先の調査: 列の行と、開いた欄の、出力とセンド。 */
export function routingSurveys(state: Script): Survey[] {
  return [
    controlSurvey("routing-rows", (page) => open(page, state, { lenient: true }), ".route-open"),
    controlSurvey("routing-panel", (page) => openRouting(page, state), `.routing :is(${CONTROLS}), .chain-add`),
  ];
}

/** `dialogs` の台本 (visual/scripts/dialogs.ts) のサンプラーを開く。 */
const openSampler = (state: Script, dialogs: SamplerScript, picking: boolean) => async (page: Page) => {
  await open(page, state, { lenient: true, dialogs });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: "<track> 1 Source", exact: true }).click();
  // 鳴らせる音なら波形の絵が、鳴らせない音なら理由が出るまで待つ (部品は、そのときの画面で数える)。
  await page.locator(".wave-shape[d^=M], .sample-state button").first().waitFor({ state: "attached" });
  if (picking) await page.getByRole("button", { name: /^(?:音|表)を選ぶ…$/u }).click();
  await expect(page.locator(".sample-picker")).toHaveCount(picking ? 1 : 0);
};
type SamplerScript = Extract<keyof typeof DIALOG_SCRIPTS, `map_${"sampler" | "own_table"}${string}`>;

/** サンプラーの調査: つまみと波形のハンドル、音を選ぶ欄、鳴らせないときにできること。 */
export function samplerSurveys(state: Script): Survey[] {
  const STUCK = ["map_sampler_missing", "map_sampler_damaged", "map_sampler_over"] as const;
  return [
    controlSurvey(
      "sampler",
      openSampler(state, "map_sampler", false),
      `${PANEL} .device-body :is(${CONTROLS}):not(.sample-picker *)`,
    ),
    controlSurvey("sampler-picker", openSampler(state, "map_sampler", true), `.sample-picker :is(${CONTROLS})`, 1),
    ...STUCK.map((script) => controlSurvey(script, openSampler(state, script, false), ".sample-state button", 1)),
    // つまみは、aoto の表と同じ (`synthSurvey`)。
    controlSurvey("own-table", openSampler(state, "map_own_table", false), `${PANEL} .sample-head button`, 1),
    controlSurvey("own-table-picker", openSampler(state, "map_own_table", true), `.sample-picker :is(${CONTROLS})`, 1),
    controlSurvey("own-table-missing", openSampler(state, "map_own_table_missing", false), ".sample-state button", 1),
  ];
}

/** `dialogs` の台本のオーディオトラックの、いちばん上のクリップか、いちばん下の空のスロットを開く。 */
export const openClip = (state: Script, dialogs: ClipScript, empty: boolean) => async (page: Page) => {
  await open(page, state, { lenient: true, dialogs });
  const slots = page.locator(".column:has(.clip)").last().locator(".clip");
  if (empty) await slots.last().dblclick();
  else await slots.first().click();
  await page.locator(".wave-shape[d^=M], .sample-state button, .sample-picker").first().waitFor({ state: "attached" });
};
type ClipScript = Extract<keyof typeof DIALOG_SCRIPTS, `map_clips${string}` | "map_slices" | "map_record_ready">;

/** 音のテンポが聞こえたクリップを開いたところ。答えは、絵とは別に届く。 */
const openHeard = (state: Script) => async (page: Page) => {
  await openClip(state, "map_clips", false)(page);
  await page.locator("[data-operation=warp_heard]").first().waitFor();
};

/** オーディオクリップの調査: 起動の設定、波形のハンドルとつまみ、空のスロットに置く音、鳴らせないときにできること。 */
export function clipSurveys(state: Script): Survey[] {
  const STUCK = ["map_clips_missing", "map_clips_damaged"] as const;
  return [
    // ワープの段は、もとのテンポを決めたクリップで調べる (visual/mapWarp.ts)。ここでは、押せないボタンが並ぶ。
    controlSurvey("clip-sound", openClip(state, "map_clips", false), `.clip-sound :is(${CONTROLS}):not(.warp-bar *)`),
    controlSurvey("clip-loop", openClip(state, "map_clips", false), "[data-operation=clip_loop]", 1),
    controlSurvey("clip-tempo", openHeard(state), "[data-operation=warp_heard]", 1),
    controlSurvey("clip-long-tempo", openClip(state, "map_clips_over", false), "[data-operation=tempo_hear]", 1),
    controlSurvey("clip-empty", openClip(state, "map_clips", true), `.sample-picker :is(${CONTROLS})`, 1),
    controlSurvey("clip-record", openClip(state, "map_clips", true), ".roll-bar button", 1),
    ...STUCK.map((script) => controlSurvey(script, openClip(state, script, false), ".sample-state button", 1)),
  ];
}

/** シンセ (FM、ウェーブテーブル) の音源の調査: ほかの音源にはないつまみ。 */
export const synthSurvey = (id: "fm" | "wavetable" | "analog", state: Script): Survey => {
  const source = state.project.tracks[0]?.devices.findIndex((device) => device.kind === "instrument") ?? 0;
  return controlSurvey(id, (page) => openDevice(page, state, source), `${PANEL} .device-body :is(${CONTROLS})`);
};

/** 欄の中だけで効くキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "chain-keys",
  size: SLICE,
  items: async (page) => {
    await openDevice(page, state, 1);
    return keyRows("chain")
      .filter(({ name }) => name !== CROSS)
      .map(({ act, ...row }) => async () => {
        await takeReceived(page);
        await act(page);
        return [{ ...row, sends: sendsOf(await takeReceived(page)) }];
      });
  },
});

/**
 * 欄の調査: デバイスの見出しと足すボタン、キー、欄の見出し、そして、デバイスの種類ごとのつまみ。
 * `map_*` の台本のチェーンには、どの種類も 1 つずつある。表は、この順に並ぶ。
 */
export function chainSurveys(state: Script): Survey[] {
  const at = (device: number) => (page: Page) => openDevice(page, state, device);
  const devices = state.project.tracks[0]?.devices ?? [];
  return [
    controlSurvey(
      "chain-devices",
      at(0),
      `${PANEL} :is(.device-head button:not(.device-presets, .device-group), .chain-add)`,
    ),
    keySurvey(state),
    controlSurvey("chain-head", at(1), `${PANEL} .chain-head button`),
    controlSurvey(
      "chain-master",
      async (page) => {
        await open(page, state, { lenient: true });
        await page.getByRole("button", { name: "Master のデバイスチェーン", exact: true }).click();
      },
      `${PANEL} :is(.chain-head button, .chain-add)`,
      1,
    ),
    ...devices.map((_device, index) =>
      controlSurvey(
        `chain-device${index + 1}`,
        at(index),
        `${PANEL} :is(.device-group, .device-body :is(${CONTROLS}))`,
      ),
    ),
    ...presetSurveys(state),
  ];
}
