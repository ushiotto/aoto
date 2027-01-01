// 使っている音声ファイルの、ディスクでの状態を、どれが新しいかを決めて表示に入れる。DOM に依存しない。
//
// 答えないドライブでは、アプリは見終わるのを待たずに、「まだ見ている途中」と答える (`aoto_ipc::OnDisk`)。見えたものは、あとから
// `sounds_seen` で届く。答えより先に届くこともあるので、取っておく。新しいかどうかは、見た番号 (`look`) だけで決める。
import type { AssetState, OnDisk, SoundsSeen } from "../types";
import type { DrawnView } from "./songContent";

/** 画面が持つ形。状態の無い音声ファイルは、まだ見ていない (「ある」ではない)。 */
export interface DrawnDisk {
  asset_files?: readonly AssetState[];
  asset_folder?: string;
  asset_help?: string;
  /** 何回めに見たものか。 */
  look?: number;
  /** これより大きい番号で見たものを待っている。 */
  looking?: number;
}

/** アプリから届いたものを、画面が持つ形に。項目が無ければ、音声ファイルを使っていない。 */
export function drawnDisk(sent: OnDisk | undefined): DrawnDisk {
  if (sent === undefined) return {};
  if ("looking" in sent) return { looking: sent.looking.after };
  const { look, files, folder, help } = sent.seen;
  return {
    look,
    asset_files: files,
    ...(folder !== undefined && { asset_folder: folder }),
    ...(help !== undefined && { asset_help: help }),
  };
}

function diskOf({ asset_files: files, asset_folder: folder, asset_help: help, look, looking }: DrawnView): DrawnDisk {
  return {
    ...(files && { asset_files: files }),
    ...(folder !== undefined && { asset_folder: folder }),
    ...(help !== undefined && { asset_help: help }),
    ...(look !== undefined && { look }),
    ...(looking !== undefined && { looking }),
  };
}

/** `view` の、ディスクでの状態だけを `disk` に替えたもの。 */
function withDisk(view: DrawnView, disk: DrawnDisk): DrawnView {
  const {
    asset_files: _files,
    asset_folder: _folder,
    asset_help: _help,
    look: _look,
    looking: _looking,
    ...rest
  } = view;
  return { ...rest, ...disk };
}

/** `shown` に、同じ状態の `incoming` の、ディスクでの状態を入れたもの。 */
export const withDiskOf = (shown: DrawnView, incoming: DrawnView): DrawnView => withDisk(shown, diskOf(incoming));

/** 状態 `seen` を、`after` より新しく見たものを待っているところに入れる。足りていれば、もう待たない。 */
function settled({ looking: _looking, ...seen }: DrawnDisk, after: number | undefined): DrawnDisk {
  return after === undefined || (seen.look ?? 0) > after ? seen : { ...seen, looking: after };
}

/**
 * 届いた表示 `incoming` に、いま出している `shown` の状態を引きつぐ: まだ見ている途中のものと、`shown` より前に見たものには。
 * 別の文書と、別の場所へ保存したあとのものには、引きつがない (見ていたのは、別のフォルダ)。
 */
export function keepingSeen(incoming: DrawnView, shown: DrawnView | null): DrawnView {
  if (shown === null || shown.document !== incoming.document || shown.path !== incoming.path) return incoming;
  if (shown.look === undefined || (incoming.project.assets ?? []).length === 0) return incoming;
  const { look, looking } = incoming;
  const isOlder = look === undefined ? looking !== undefined : look < shown.look;
  return isOlder ? withDisk(incoming, settled(diskOf(shown), looking)) : incoming;
}

/** `view` に、見えたという知らせ `told` を当てたもの。もっと新しく見たものが入っていれば、そのまま。 */
export function withSeen(view: DrawnView, told: SoundsSeen | null): DrawnView {
  if (told === null || told.document !== view.document || (view.project.assets ?? []).length === 0) return view;
  // 引きつぐ状態が無ければ、見ていたのは、保存する前のフォルダかもしれない: 答えのあとに見たものだけを当てる。
  if (told.seen.look <= (view.look ?? view.looking ?? 0)) return view;
  return withDisk(view, settled(drawnDisk({ seen: told.seen }), view.looking));
}
