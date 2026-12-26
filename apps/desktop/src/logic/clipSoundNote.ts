// 開いたオーディオクリップが鳴るか、鳴らないならなぜか。DOM に依存しない。
import type { Project, View } from "../types";
import type { SoundClip } from "./clips";
import { assetOf } from "./sampler";
import { sampleNote } from "./sampleState";

/** 区間がファイルの外にあって、何も鳴らないか (アセットを短いファイルに差し替えたとき。Rust の `AudioClip::spans` が `None`)。 */
function isOutsideFile(project: Project, clip: SoundClip): boolean {
  const asset = assetOf(project, clip.audio.asset);
  return asset !== null && clip.audio.region.start >= asset.source.frames;
}

/** 開いたオーディオクリップの欄に出す文: 鳴らない理由か、値の変え方。区間が外なら、音が読めていても鳴らない。 */
export function clipSoundNote(view: Pick<View, "project" | "samples">, clip: SoundClip): string {
  const note = sampleNote(view, clip.audio.asset);
  if (note?.stuck === true) return note.text;
  if (isOutsideFile(view.project, clip)) {
    return "鳴らす区間が、いまのファイルの終わりより後ろにあるので、鳴りません。CLI の clip-set-region で、区間を直してください";
  }
  return note?.text ?? "この音を鳴らします。区間・ループ・音量・高さは、CLI の clip-set-region などで変えられます。";
}
