// 機能地図 (docs/feature-map.md) の、デバイスチェーンの欄の行。種類ごとに、つまみをすべて動かして回る。
import { expect, type Locator, type Page } from "@playwright/test";
import { open, sendsOf, takeReceived } from "./app";
import { CONTROLS, describeControl } from "./controls";
import type { Row } from "./featureMap";
import { keyRows, type Act, type Gesture } from "./mapKeys";
import { SLICE, type Survey } from "./mapParts";
import { presetSurveys } from "./mapPresets";
import type { DIALOG_SCRIPTS } from "./scripts/dialogs";
import type { Script } from "./stage";

/** 部品を (dx, dy) だけドラッグする。`key` を押したままにもできる。 */
export const drag =
  (element: Locator, dx: number, dy: number, key?: string): Act =>
  async (page) => {
    await element.scrollIntoViewIfNeeded();
    const box = await element.boundingBox();
    if (!box) throw new Error("部品が画面に出ていません");
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    if (key !== undefined) await page.keyboard.down(key);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 2 });
    await page.mouse.up();
    if (key !== undefined) await page.keyboard.up(key);
  };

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

/** 消すボタン: 見出しがその場で確認 (Yes / No) に替わる。 */
const removeGestures = (remove: Locator): Gesture[] =>
  ["Yes", "No"].map((choice) => ({
    gesture: `クリックして ${choice}`,
    act: async (page) => {
      await remove.click();
      await page.getByRole("alertdialog").getByRole("button", { name: choice, exact: true }).click();
    },
  }));

async function gesturesOf(element: Locator, role: string): Promise<Gesture[]> {
  const classes = await element.evaluate((node) => Array.from(node.classList));
  if (classes.includes("dial")) return dialGestures(element);
  if (classes.includes("eq-handle")) return handleGestures(element);
  if (classes.includes("wave-handle")) return [{ gesture: "左右にドラッグ", act: drag(element, 12, 0) }];
  if (classes.includes("device-remove")) return removeGestures(element);
  if (classes.includes("device-grip")) return [{ gesture: "上下にドラッグ", act: drag(element, 0, 60) }];
  if (role === "combobox") {
    const other = await element.evaluate((node) =>
      node instanceof HTMLSelectElement ? (node.selectedIndex + 1) % node.options.length : 0,
    );
    return [{ gesture: "選択", act: () => element.selectOption({ index: other }) }];
  }
  return [{ gesture: "クリック", act: () => element.click() }];
}

const PANEL = "section.chain";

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
      const control = await describeControl(element);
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
    controlSurvey("routing-panel", (page) => openRouting(page, state), `.routing :is(${CONTROLS})`),
  ];
}

/** `dialogs` の台本 (visual/scripts/dialogs.ts) のサンプラーを開く。 */
const openSampler = (state: Script, dialogs: SamplerScript, picking: boolean) => async (page: Page) => {
  await open(page, state, { lenient: true, dialogs });
  await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
  await page.getByRole("button", { name: "<track> 1 Source", exact: true }).click();
  // 鳴らせる音なら波形の絵が、鳴らせない音なら理由が出るまで待つ (部品は、そのときの画面で数える)。
  await page.locator(".wave-shape[d^=M], .sample-state button").first().waitFor({ state: "attached" });
  if (picking) await page.getByRole("button", { name: "音を選ぶ…", exact: true }).click();
  await expect(page.locator(".sample-picker")).toHaveCount(picking ? 1 : 0);
};
type SamplerScript = Extract<keyof typeof DIALOG_SCRIPTS, `map_sampler${string}`>;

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
type ClipScript = Extract<keyof typeof DIALOG_SCRIPTS, `map_clips${string}` | "map_record_ready">;

/** オーディオクリップの調査: 起動の設定、波形のハンドルとつまみ、空のスロットに置く音、鳴らせないときにできること。 */
export function clipSurveys(state: Script): Survey[] {
  const STUCK = ["map_clips_missing", "map_clips_damaged"] as const;
  return [
    // ワープの段は、もとのテンポを決めたクリップで調べる (visual/mapWarp.ts)。ここでは、押せないボタンが並ぶ。
    controlSurvey("clip-sound", openClip(state, "map_clips", false), `.clip-sound :is(${CONTROLS}):not(.warp-bar *)`),
    controlSurvey("clip-loop", openClip(state, "map_clips", false), "[data-operation=clip_loop]", 1),
    controlSurvey("clip-empty", openClip(state, "map_clips", true), `.sample-picker :is(${CONTROLS})`, 1),
    controlSurvey("clip-record", openClip(state, "map_clips", true), ".roll-bar button", 1),
    ...STUCK.map((script) => controlSurvey(script, openClip(state, script, false), ".sample-state button", 1)),
  ];
}

/** ラックの調査: チェーンの行。中のデバイスの部品は、ラックの外のものと同じ。 */
export const rackSurveys = (state: Script): Survey[] => [
  controlSurvey(
    "chain-racks",
    async (page) => {
      await open(page, state, { lenient: true });
      await page.getByRole("button", { name: "<track> のデバイスチェーン", exact: true }).click();
    },
    `${PANEL} .rack-chain`,
    1,
  ),
];

/** 欄の中だけで効くキー。 */
const keySurvey = (state: Script): Survey => ({
  id: "chain-keys",
  size: SLICE,
  items: async (page) => {
    await openDevice(page, state, 1);
    return keyRows("chain").map(({ act, ...row }) => async () => {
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
    controlSurvey("chain-devices", at(0), `${PANEL} :is(.device-head button:not(.device-presets), .chain-add)`),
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
      controlSurvey(`chain-device${index + 1}`, at(index), `${PANEL} .device-body :is(${CONTROLS})`),
    ),
    ...presetSurveys(state),
  ];
}
