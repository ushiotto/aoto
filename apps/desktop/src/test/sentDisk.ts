// アプリ役が、画面に渡す音声ファイルの状態 (Rust の `aoto_ipc::OnDisk` と同じ形)。
import type { OnDisk, View } from "../types";

/** `view` の音声ファイルの状態と、音の読み込みの状態を、アプリが送る形にしたもの。並びは、いつも新しい。 */
export function withSentDisk(sent: View) {
  const { asset_files: files, asset_folder: folder, asset_help: help, look, looking, samples, ...view } = sent;
  const seen = files && {
    look: look ?? 1,
    files: [...files],
    ...(folder !== undefined && { folder }),
    ...(help !== undefined && { help }),
  };
  const unseen: OnDisk | undefined = looking === undefined ? undefined : { looking: { after: looking } };
  const disk = unseen ?? (seen && { seen });
  return { ...view, ...(samples && { samples: [...samples] }), ...(disk && { on_disk: disk }) };
}
