// 画面の状態を 1 つずつ作り、スクリーンショットを撮って、基準の画像・デザインの決まり・機能地図と突き合わせる。
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { requestToCli, toCli } from "../src/logic/cli";
import { actOnNotes, DOCUMENT, dragMarker, open, showLane, showMarker, takeReceived, grippable } from "./app";
import { listControls } from "./controls";
import { DESIGN_MESSAGE, designProblems, hiddenParts, ROOM_MESSAGE } from "./designGuard";
import { unmapped } from "./featureMap";
import { LAYOUT_MESSAGE, layoutProblems } from "./layoutGuard";
import { DIALOG_SCRIPTS } from "./scripts/dialogs";
import { audioStepsOf, scriptOf, SHOTS } from "./shots";

const OUT = join(import.meta.dirname, "out");

/** ダイアログが出ているあいだ、うしろの帯のボタンを押しても、フォーカスを外して Space を押しても、何も送らない。 */
async function expectTransportBehind(page: Page) {
  await takeReceived(page);
  const bar = page.getByRole("region", { name: "トランスポート", includeHidden: true });
  const buttons = await bar.locator("button").all();
  expect(buttons.length).toBeGreaterThan(4);
  for (const button of buttons) await button.click({ force: true });
  await page.keyboard.press("Space");
  expect(await takeReceived(page)).toEqual([]);
}

for (const shot of SHOTS) {
  test(`${shot.name}: ${shot.shows}`, async ({ page }, testInfo) => {
    const script = scriptOf(shot);
    await open(page, script, {
      path: shot.path ?? null,
      audio: shot.hears ?? shot.preferences?.audio ?? "running",
      ...(shot.dialogs ? { dialogs: shot.dialogs.script } : {}),
    });

    const status = page.getByRole("contentinfo");
    if (shot.opens !== undefined) {
      await takeReceived(page);
      await page.getByRole("button", { name: shot.opens, exact: true }).click();
      expect(await takeReceived(page)).toEqual([]);
    }
    for (const [index, name] of (shot.clicks ?? []).entries()) {
      const step = script.steps[index];
      if (!step)
        throw new Error(`台本 ${shot.script} に ${index + 1} 手めがありません (visual/shots.ts の clicks が多い)。`);
      await takeReceived(page);
      await page.getByRole("button", { name, exact: true }).click();
      // 下の帯に出るのは、画面がいま送った依頼の行 (見ていた文書と revision が付き、つまみの操作にはジェスチャーの合言葉も付く)。
      // 送った Command が台本の手と同じことは、偽の API (fakeApi.ts) が確かめている。
      const [sent] = await takeReceived(page);
      if (sent?.op !== "dispatch") throw new Error(`「${name}」を押しても Command が送られませんでした。`);
      expect(toCli(sent.command)).toBe(toCli(step.command));
      await expect(status.getByText(`$ ${requestToCli(sent)}`, { exact: true })).toBeVisible();
      await expect(status.locator("span.result")).toHaveText("error" in step ? step.error : "ok");
    }
    if (shot.last !== undefined) {
      await takeReceived(page);
      await page.getByRole("button", { name: shot.last, exact: true }).click();
      expect(await takeReceived(page)).toEqual([]);
    }
    if (shot.chain) {
      await takeReceived(page);
      const { track, device } = shot.chain;
      await page.getByRole("button", { name: `${track} のデバイスチェーン`, exact: true }).click();
      const panel = page.getByRole("region", { name: "デバイスチェーン" });
      await panel.getByRole("button", { name: `${track} ${device}`, exact: true }).click();
      await expect(panel.locator(".device.open")).toHaveCount(1);
      // 欄を開くのも、つまみを出すのも、画面だけのこと。
      expect(await takeReceived(page)).toEqual([]);
    }
    if (shot.maps !== undefined) {
      await page.getByRole("button", { name: shot.maps, exact: true }).click();
      expect(await takeReceived(page)).toEqual([]);
    }
    if (shot.routing !== undefined) {
      await takeReceived(page);
      await page.getByRole("button", { name: new RegExp(`^${shot.routing} の行き先:`, "u") }).click();
      await expect(page.getByRole("region", { name: "行き先" })).toBeVisible();
      expect(await takeReceived(page)).toEqual([]);
    }
    if (shot.preferences) {
      const steps = audioStepsOf(shot);
      await page.getByRole("button", { name: "音声の設定", exact: true }).click();
      const panel = page.getByRole("region", { name: "音声の設定" });
      await expect(panel).toBeVisible();
      if (shot.preferences.face !== undefined) {
        await panel.getByRole("button", { name: shot.preferences.face, exact: true }).click();
        // 台本の鍵盤か、入力デバイスか、割り当ての一覧が出るまで待つ (状態は、面を開いてから読む)。
        const ready = {
          MIDI: panel.getByRole("button", { name: "KEYS", exact: true }),
          Input: panel.getByRole("combobox", { name: "入力デバイス" }),
          Map: panel.getByRole("list", { name: "割り当ての一覧" }).getByText("Keys").first(),
        };
        await expect(ready[shot.preferences.face]).toBeVisible();
      }
      if (shot.preferences.learning) {
        await takeReceived(page);
        await panel.getByRole("button", { name: "割り当てる", exact: true }).click();
        await expect(panel.getByText("割り当てる部品を押してください")).toBeVisible();
        expect(await takeReceived(page)).toEqual([]);
      }
      for (const [index, act] of shot.preferences.acts.entries()) {
        const step = steps[index];
        if (!step) throw new Error(`音声の台本 ${shot.preferences.audio} に ${index + 1} 手めがありません。`);
        await takeReceived(page);
        if ("select" in act)
          await panel.getByRole("combobox", { name: act.select }).selectOption({ label: act.option });
        else await panel.getByRole("button", { name: act.click, exact: true }).click();
        // 送った依頼が台本の手と同じことは、偽の API (fakeApi.ts) が確かめている。下の帯には、その依頼の行が出る。
        const [sent] = await takeReceived(page);
        if (sent === undefined)
          throw new Error(`音声の設定の操作 ${JSON.stringify(act)} で、依頼が送られませんでした。`);
        expect(requestToCli(sent)).toBe(requestToCli(step.request));
        await expect(status.getByText(`$ ${requestToCli(sent)}`, { exact: true })).toBeVisible();
        await expect(status.locator("span.result")).toHaveText("error" in step ? step.error : "ok");
      }
    }
    if (shot.keys) {
      await takeReceived(page);
      for (const key of shot.keys.press) await page.keyboard.press(key);
      await expect(page.getByRole("alertdialog", { name: shot.keys.dialog, exact: true })).toBeVisible();
      // ダイアログを開くだけでは、何も送らない (終える依頼は、選んだあと)。
      expect(await takeReceived(page)).toEqual([]);
    }
    if (shot.dialogs) {
      const { presses, slot, types, sound } = shot.dialogs;
      if (slot !== undefined) {
        await page.locator("main.session").focus();
        // はじめの 1 度は、左上のスロットを選ぶ。
        const arrows = Array.from({ length: 1 + slot.right + slot.down }, (_, at) =>
          at <= slot.right ? "ArrowRight" : "ArrowDown",
        );
        for (const arrow of arrows) await page.keyboard.press(arrow);
        await expect(page.locator(".clip.selected")).toBeVisible();
      }
      for (const name of presses) await page.getByRole("button", { name, exact: true }).click();
      if (types !== undefined) await page.keyboard.insertText(types);
      if (sound) {
        await page.getByRole("option", { name: sound.name }).click();
        await expect(page.locator(".found-wave")).toHaveAttribute("aria-busy", "false");
        for (const name of sound.presses) await page.getByRole("button", { name, exact: true }).click();
      }
      const dialog = page.getByRole("alertdialog");
      if (shot.dialogs.shows === null) await expect(dialog).toHaveCount(0);
      else await expect(page.getByRole("alertdialog", { name: shot.dialogs.shows, exact: true })).toBeVisible();
      // 送った依頼は、どれも台本の手 (偽の API は、台本の手に当たる依頼が来るたびに、それを 1 つ減らす)。
      // 起動したときに音声と MIDI の状態を、音声の設定を開いたときにデバイスの一覧を、1 度だけ読む依頼は、数えない。
      const left = await page.evaluate(() => window.aotoStage?.documentSteps.length);
      const asked = (await takeReceived(page)).filter(
        ({ op }) => !["audio_status", "midi_status", "audio_devices"].includes(op),
      );
      expect(asked).toHaveLength(DIALOG_SCRIPTS[shot.dialogs.script].steps.length - (left ?? 0));
    }
    if (shot.lane) await showLane(page, shot.lane);
    if (shot.marker !== undefined) await showMarker(page, shot.marker);
    if (shot.saveAs) {
      await page.getByRole("button", { name: "Save As", exact: true }).click();
      // 保存先は場所を書いて送り、見ていた文書と revision を添える (この状態では、まだ何も編集していない)。
      const line = requestToCli({
        op: "save",
        path: shot.path ?? null,
        expected_document: DOCUMENT,
        expected_revision: script.revision,
      });
      await expect(status.getByText(`$ ${line}`, { exact: true })).toBeVisible();
    }
    if (shot.scrolled) {
      await page.getByRole("main").evaluate((session) => {
        session.scrollTo({ left: session.scrollWidth, top: session.scrollHeight, behavior: "instant" });
      });
    }
    if (shot.carries) {
      await takeReceived(page);
      await grippable(page, shot.carries.from).hover();
      await page.mouse.down();
      await page.getByRole("button", { name: shot.carries.to, exact: true }).hover({ force: true });
      await expect(page.locator(".clip.lifted, .sound-row.carrying")).toHaveCount(1);
      await expect(page.locator(".clip:is(.landing, .refused)")).toHaveCount(1);
      expect(await takeReceived(page)).toEqual([]);
    } else if (shot.notes) await actOnNotes(page, shot.notes);
    else if (shot.drags === undefined) await page.mouse.move(0, 0);
    else await dragMarker(page, shot.drags);

    const image = `${shot.name}.png`;
    await page.screenshot({ path: join(OUT, testInfo.project.name, image), animations: "disabled", caret: "hide" });

    expect.soft(await designProblems(page), DESIGN_MESSAGE).toEqual([]);
    expect.soft(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
    expect.soft(await hiddenParts(page, shot.seen ?? {}), ROOM_MESSAGE).toEqual([]);
    expect
      .soft(
        unmapped(await listControls(page)),
        "docs/feature-map.md に載っていない部品が画面にあります。scripts/update-visual.sh で機能地図を作り直してください (どの状態でも出ない部品なら、機能地図用の台本 map_* に、その部品が出る状態を足す)。",
      )
      .toEqual([]);
    await expect(
      page,
      "画面が基準の画像と違います。変えるつもりがなかったなら、いまの変更が見た目を変えています。意図した変更なら、CI の artifact `visual` (report/index.html に expected / actual / diff) で違いを確かめ、scripts/update-visual.sh --from-ci で基準を CI の画像に置き換えて、画像の差分をコミットしてください。",
    ).toHaveScreenshot([testInfo.project.name, image]);

    // 見えていないハンドルは、フォーカスを受けると、見えるところへ動く (layoutGuard.ts は、見えていないあいだだけ、数えない)。
    const names = await page
      .locator(".wave-handle.away")
      .evaluateAll((handles) => handles.map((handle) => handle.getAttribute("aria-label") ?? ""));
    for (const name of names) {
      const handle = page.getByRole("slider", { name, exact: true });
      await handle.focus();
      await expect(handle).not.toHaveClass(/away/u);
      await expect(handle).toBeInViewport({ ratio: 1 });
    }
    // 拡大して外に出たら、フォーカスは残らず、矢印は何も動かさない。
    if (names.length > 0) {
      await takeReceived(page);
      for (const key of ["0", "=", "=", "=", "="]) await page.keyboard.press(key);
      await expect(page.locator(".wave-handle:focus")).toHaveCount(0);
      await page.keyboard.press("ArrowRight");
      expect(await takeReceived(page)).toEqual([]);
      expect.soft(await layoutProblems(page), LAYOUT_MESSAGE).toEqual([]);
    }

    // 欄の中で尋ねる確認 (プリセットを消すなど) は、画面のほかを止めない。
    if (await page.locator("[role=alertdialog][aria-modal=true]").isVisible()) await expectTransportBehind(page);
  });
}
