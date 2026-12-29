// 見つけた音の、取り込む行き先。どれも依頼 1 つ (`asset_import`) で、参照と行き先が Undo 1 回で戻る。DOM に依存しない。
import { lostText, type Choice } from "./soundChoice";
import type { Imported, ImportTarget, Project, SoundEntry } from "../types";
import type { FoundWave } from "./foundOutline";
import { plain } from "./plainText";
import { samplerOf } from "./sampler";
import { chosenSlot, openEmpty, slotIds, type Chosen, type Slot } from "./slots";
import { soundRow } from "./sounds";

export interface FoundTarget {
  what: "slot" | "sampler" | "pad" | "new_track" | "project";
  /** ボタンの文字: 押す前に、どこへ入るかが分かる。 */
  label: string;
  title: string;
  into?: ImportTarget;
}

/**
 * いま入れられるところ。スロットとサンプラーは、選んでいるスロットのもの。シーンが 1 つもなければ、トラックは作れない。
 * どのスロットも選んでいなければ、新しいトラックは、はじめのシーンに置く。
 */
export function foundTargets(project: Project, selected: Chosen | null): FoundTarget[] {
  const at = chosenSlot(selected);
  const targets: FoundTarget[] = [];
  const empty = openEmpty(project, at);
  if (empty) {
    const { track, slot } = empty;
    const place = `${plain(track.name)} › シーン ${String(slot.number)}`;
    const into = { type: "slot" as const, ...slotIds({ track: track.id, scene: slot.scene.id }) };
    targets.push({ what: "slot", label: place, title: `この音を取り込み、${place} に置く (Enter)`, into });
  }
  const track = project.tracks.find(({ id }) => id === selected?.track);
  if (track !== undefined && samplerOf(project, track.id) !== null) {
    const place = `${plain(track.name)} › サンプラー`;
    const into = { type: "sampler" as const, track: { id: track.id } };
    targets.push({ what: "sampler", label: place, title: `この音を取り込み、${place} の音にする`, into });
  }
  const picked = project.scenes.findIndex(({ id }) => id === at?.scene);
  const number = Math.max(picked, 0);
  const scene = project.scenes[number];
  if (scene !== undefined) {
    const place = `新しいトラック › シーン ${String(number + 1)}`;
    const into = { type: "new_audio_track" as const, scene: { id: scene.id } };
    targets.push({
      what: "new_track",
      label: place,
      title: `この音を取り込み、オーディオトラックを作って、シーン ${String(number + 1)} に置く`,
      into,
    });
  }
  targets.push({
    what: "project",
    label: "取り込むだけ",
    title: "この音を取り込み、プロジェクトの音声ファイルに加える。どこにも置かない",
  });
  return targets;
}

/** 取り込めない音の、理由。取り込めるなら null。 */
function notImportable(sound: SoundEntry): string | null {
  if (sound.missing === true) return "フォルダが、いま読めません。つないで調べ直すと、使えます";
  return sound.problem === undefined ? null : `取り込めません: ${soundRow(sound).detail}`;
}

/** 選んでいる音を、見ることも取り込むこともできないわけ。できるなら null。 */
export const unusable = (choice: Choice): string | null => lostText(choice) ?? notImportable(choice.sound);

/**
 * 選んでいる音を、いま取り込めないわけ。取り込めるなら null。キーもボタンも、これだけで決める。`wave` は、その音の波形
 * (読もうとして、もうないと分かることがある)、`busy` は、前の取り込みが終わっていないか。
 */
export function whyNotImport(choice: Choice, wave: FoundWave, busy: boolean): string | null {
  const lost = wave.state === "failed" && wave.why.lost ? wave.why.text : null;
  return unusable(choice) ?? lost ?? (busy ? "前の取り込みが終わるのを待っています" : null);
}

/** 取り込んだ音の入ったスロット。スロットでなければ null。 */
export const slotOf = (imported: Imported | undefined): Slot | null =>
  imported?.track === undefined || imported.scene === undefined
    ? null
    : { track: imported.track, scene: imported.scene };
