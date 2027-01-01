// 見つけた音の、取り込む行き先。どれも依頼 1 つ (`asset_import`) で、参照と行き先が Undo 1 回で戻る。DOM に依存しない。
import { lostText, type Choice } from "./soundChoice";
import type { Imported, ImportTarget, Project, SceneId, SoundEntry, TrackId } from "../types";
import type { FoundWave } from "./foundOutline";
import { plain } from "./plainText";
import { samplerOf, TABLE_FORM, waveTableOf } from "./sampler";
import { chosenSlot, openEmpty, slotIds, type Chosen, type Slot } from "./slots";
import { soundRow } from "./sounds";

export interface FoundTarget {
  what: "slot" | "sampler" | "table" | "pad" | "new_track" | "sliced" | "project" | "midi" | "several";
  /** ボタンの文字: 押す前に、どこへ入るかが分かる。 */
  label: string;
  title: string;
  into?: ImportTarget;
}

/** `number` 番めのシーンに、トラックを足して入れるところ: そのまま置くか、切り分けて並べる。 */
function newTracks(id: SceneId, number: number): FoundTarget[] {
  const scene = { id };
  const at = `シーン ${String(number)}`;
  return [
    {
      what: "new_track",
      label: `新しいトラック › ${at}`,
      title: `この音を取り込み、オーディオトラックを作って、${at} に置く`,
      into: { type: "new_audio_track", scene },
    },
    {
      what: "sliced",
      label: `切り分ける › ${at}`,
      title: `この音を打音の頭で切り分け、ドラムのトラックを作って、${at} に並べる。切れ目を見てから切るなら、新しいトラックに置いて、クリップの「スライス」で`,
      into: { type: "sliced", scene, by: { type: "hits" } },
    },
  ];
}

/** トラック `id` の音源のうち、音の入るところ: サンプラーか、ウェーブテーブル。ほかの音源か、もう無ければ null。 */
export function sourceTarget(project: Project, id: TrackId): FoundTarget | null {
  const track = project.tracks.find((one) => one.id === id);
  if (track === undefined) return null;
  const at = { id };
  if (samplerOf(project, id) !== null) {
    const place = `${plain(track.name)} › サンプラー`;
    const into = { type: "sampler" as const, track: at };
    return { what: "sampler", label: place, title: `この音を取り込み、${place} の音にする`, into };
  }
  if (waveTableOf(project, id) === null) return null;
  const place = `${plain(track.name)} › ウェーブテーブル`;
  const into = { type: "table" as const, track: at };
  return { what: "table", label: place, title: `この音を取り込み、${place} の表にする (${TABLE_FORM})`, into };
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
  const source = selected && sourceTarget(project, selected.track);
  if (source) targets.push(source);
  const picked = project.scenes.findIndex(({ id }) => id === at?.scene);
  const number = Math.max(picked, 0);
  const scene = project.scenes[number];
  if (scene !== undefined) targets.push(...newTracks(scene.id, number + 1));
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

/** 取り込めたことの言い方。切り分けたなら、何枚になったかも。 */
export function importedText({ label, into }: FoundTarget, slices?: number): string {
  if (into === undefined) return "取り込みました";
  return slices === undefined ? `取り込みました: ${label}` : `切り分けました: ${String(slices)} 枚`;
}
