// セッションのマス目 (トラック × シーン) と、そこで選ぶ・鳴らす操作。DOM に依存しない。
// 「どれか」は ID で決める。並びの位置は、表示する番号にだけ使う。
import type {
  Asset,
  Clip,
  ClipId,
  ClipSummary,
  Host,
  PlacedClipSummary,
  Project,
  Scene,
  SceneId,
  SlotState,
  Track,
  TrackId,
  TrackRole,
  View,
} from "../types";
import type { Intent, ScreenCommand } from "./action";
import { clipsOf, contentOf, hasClips, knownClips, placementIn, takesNotes } from "./clips";

/** デバイスのチェーンの持ち主の名前: トラック (リターン・グループも) の ID か、マスター。 */
export type HostId = Host<TrackId>;

/** スロット (あるトラックの、あるシーンの行)。並びが変わっても、同じスロットを指し続ける。 */
export interface Slot {
  track: TrackId;
  scene: SceneId;
}

/** 曲に置いた配置 1 つ。クリップの ID で指す: 動いても、同じ配置を指し続ける。 */
export interface Placed {
  track: TrackId;
  clip: ClipId;
}

/** 選んでいるもの: スロットか、曲の配置。 */
export type Chosen = Slot | Placed;
export const isPlaced = (chosen: Chosen | null): chosen is Placed => chosen !== null && "clip" in chosen;
/** 選んでいるのがスロットなら、それ。配置か、何も選んでいなければ null。 */
export const chosenSlot = (chosen: Chosen | null): Slot | null => (chosen === null || isPlaced(chosen) ? null : chosen);

export function sameChosen(a: Chosen | null, b: Chosen | null): boolean {
  if (a === null || b === null) return a === b;
  if (a.track !== b.track) return false;
  return isPlaced(a) ? isPlaced(b) && a.clip === b.clip : !isPlaced(b) && a.scene === b.scene;
}

/** 依頼に書く、スロットの指し方。 */
export interface SlotIds {
  track: { id: TrackId };
  scene: { id: SceneId };
}
export const slotIds = ({ track, scene }: Slot): SlotIds => ({ track: { id: track }, scene: { id: scene } });

/** 描くスロット 1 つ。 */
export interface SlotView {
  scene: Scene;
  /** 入っているクリップ。空なら null。 */
  clip: ClipSummary | null;
  /** 表示するシーンの番号 (1 始まり)。対象を指すのには使わない。 */
  number: number;
}

/** スロットのないトラックの列に出す、役割の名前。 */
export const ROLE_NAMES: Readonly<Record<TrackRole, string>> = {
  track: "Track",
  audio: "Audio",
  return: "Return",
  group: "Group",
};

/**
 * トラックのスロットを、シーンの順に。リターンとグループには、スロットがない。中身がまだ分からないトラックのスロットも、出さない: 空のスロットと
 * 見分けられず、押すと、そこにあるクリップを知らずに変えてしまう。スロットが「まだあるか」は {@link isSlotThere}。
 */
export function slotsOf(track: Track, scenes: readonly Scene[]): SlotView[] {
  const clips = clipsOf(track);
  if (!hasClips(track) || clips === null) return [];
  return scenes.map((scene, index) => ({ scene, clip: clips[index] ?? null, number: index + 1 }));
}

/** そのスロットが、選ばれているものか。 */
export function isSelected(selected: Slot | null, track: Track, scene: Scene): boolean {
  return selected?.track === track.id && selected.scene === scene.id;
}

/** スロット `at` のトラックと中身。トラックかシーンが、もう無ければ null。 */
export function slotAt(project: Project, at: Slot): { track: Track; slot: SlotView } | null {
  const track = project.tracks.find((candidate) => candidate.id === at.track);
  const slot = track && slotsOf(track, project.scenes).find(({ scene }) => scene.id === at.scene);
  return track && slot ? { track, slot } : null;
}

/** スロット `at` が、トラックもシーンも、まだあるか。中身が分からなくても、あれば真。 */
export const isSlotThere = ({ tracks, scenes }: Project, at: Slot): boolean =>
  tracks.some((track) => track.id === at.track && hasClips(track)) && scenes.some(({ id }) => id === at.scene);

/** クリップ `clip` のあるスロット。もう無いか、分からなければ null。 */
export function slotOf(project: Project, clip: ClipId): Slot | null {
  for (const track of project.tracks) {
    const scene = project.scenes[knownClips(track).findIndex((one) => one?.id === clip)];
    if (scene) return { track: track.id, scene: scene.id };
  }
  return null;
}

/** スロットの名前を、要素に書く属性 (ドラッグが、ポインターの下のスロットを読む)。 */
export const SLOT_ATTRIBUTE = "data-slot";
export const slotAttribute = ({ track, scene }: Slot): { [SLOT_ATTRIBUTE]: string } => ({
  [SLOT_ATTRIBUTE]: `${track}/${scene}`,
});
/** 属性に書いたスロットの名前を読む。スロットの名前でなければ null。 */
export function parseSlot(name: string | null | undefined): Slot | null {
  const [, track, scene] = /^(\d+)\/(\d+)$/u.exec(name ?? "") ?? [];
  return track === undefined || scene === undefined ? null : { track: Number(track), scene: Number(scene) };
}

/**
 * 選ばれているスロットか配置の、トラックとクリップ。トラックかシーンか配置がなくなっていたら、またはスロットが空なら null
 * (CLI が消したあと、消えたものを編集しない)。
 */
export function openClip(
  project: Project,
  selected: Chosen | null,
): { track: Track; clip: ClipSummary | PlacedClipSummary } | null {
  if (isPlaced(selected)) {
    const track = project.tracks.find(({ id }) => id === selected.track);
    const placed = track && placementIn(track, selected.clip);
    return placed ? { track, clip: placed.clip } : null;
  }
  const at = selected && slotAt(project, selected);
  return at?.slot.clip ? { track: at.track, clip: at.slot.clip } : null;
}

/** 選んでいるもののトラックはあるが、そのスロット (か配置) に何があるかが、まだ分からない。 */
export function isUnknown({ tracks }: Project, selected: Chosen | null): boolean {
  const track = selected && tracks.find(({ id }) => id === selected.track);
  if (!track) return false;
  return isPlaced(selected) ? track.song?.list === null : clipsOf(track) === null;
}

/** {@link openClip} の、中身の全部。まだ中身を読んでいなければ null。 */
export function openContent(project: Project, selected: Chosen | null): { track: Track; clip: Clip } | null {
  const open = openClip(project, selected);
  const clip = open && contentOf(project, open.clip.id);
  return open && clip && { track: open.track, clip };
}

/**
 * 選ばれている、オーディオトラックの空のスロット: 音声ファイルを置けるところ。クリップがある・ほかのトラック・もう無いなら null。
 */
export function openEmpty(project: Project, selected: Slot | null): { track: Track; slot: SlotView } | null {
  const at = selected && slotAt(project, selected);
  return at?.track.role === "audio" && at.slot.clip === null ? at : null;
}

/** ノートを置ける、空のスロット。そうでなければ null。 */
export function openBlank(project: Project, selected: Slot | null): { track: Track; slot: SlotView } | null {
  const at = selected && slotAt(project, selected);
  return at && takesNotes(at.track) && at.slot.clip === null ? at : null;
}

/** 下の欄に、案内でないもの (クリップの中身か、置く音の一覧) が出るか。 */
export const opensBelow = (project: Project, selected: Chosen | null): boolean =>
  openClip(project, selected) !== null || openEmpty(project, chosenSlot(selected)) !== null;

/** 空のスロットに、音声ファイル `asset` のクリップを置く。空でなければ、アプリが断る。 */
export const putSound = (at: Slot, asset: Asset): ScreenCommand => ({
  type: "clip_set_audio",
  ...slotIds(at),
  asset: { id: asset.id },
  // 名前は、ファイルの名前から (アプリが付ける)。
  name: null,
});

/** 依頼が指すスロットが、いまも、音声ファイルを置ける空のスロットか。 */
export const isEmptyFor = (project: Project, { track, scene }: SlotIds): boolean =>
  openEmpty(project, { track: track.id, scene: scene.id }) !== null;

/**
 * スロットを 1 度押したときの操作。`active` は、そのトラックの、止まっていないスロット (src/logic/launch.ts の activeSlots)。
 * クリップがあれば起動して開く (境界を待つか、もう一度押すと止まるかは、アプリが設定から決める)。
 * 空なら、止めるだけ: 鳴っているか待っているトラックを次の境界で止め、もう止まるのを待っているなら、すぐに止める。
 * 何も鳴っていなければ、何もしない (null)。クリップを作るのは、別の操作 ({@link createClip}): 止めるつもりの連打が、
 * クリップを作らないように。選びもしない: 選ぶとピアノロールが開け閉めされて行がずれ、ダブルクリックの 2 打めが、
 * 隣のスロットに当たる。
 * 対象は ID で指す (トラック・シーン・クリップ)。
 */
export function clipClick(
  track: Track,
  slot: SlotView,
  active: readonly SlotState[],
): { command: ScreenCommand; select: boolean } | null {
  const target = { id: track.id };
  if (slot.clip) {
    return { command: { type: "clip_launch", track: target, scene: { clip: slot.clip.id } }, select: true };
  }
  if (active.length === 0) return null;
  if (active.every(({ phase }) => phase === "stopping")) {
    return { command: { type: "track_stop_now", track: target }, select: false };
  }
  return { command: { type: "track_stop", track: target }, select: false };
}

/**
 * 空のスロットに、新しいクリップを作る。送る直前の中身から決める: もうクリップがあるか、トラックかシーンがなければ、
 * 何も送らない (続けて押しても、作るのは 1 つ)。オーディオトラックにも送らない (ノートのクリップは置けない)。
 */
export const createClip =
  (at: Slot): Intent =>
  (project) => {
    const found = slotAt(project, at);
    if (found?.slot.clip !== null || !takesNotes(found.track)) return null;
    const { track, slot } = found;
    return { type: "clip_set", track: { id: track.id }, scene: { id: slot.scene.id }, name: `Clip ${slot.number}` };
  };

/**
 * ダブルクリックでクリップを作ってよいスロット。押すたびに呼び、`before` には前の答えを渡す。`detail` は、続けて何度めの
 * クリックか (`MouseEvent.detail`)。最初の 1 打から、トラックで何も鳴っても待ってもいなかったときだけ、そのスロット:
 * 1 打めが止める操作だったら、続きの連打は (その間に止まっても) 作らない。
 */
export function creatable(
  before: SceneId | null,
  slot: SlotView,
  active: readonly SlotState[],
  detail: number,
): SceneId | null {
  const idle = slot.clip === null && active.length === 0;
  return idle && (detail <= 1 || before === slot.scene.id) ? slot.scene.id : null;
}

/** 進んでいる録音が入るスロットか。録音を頼まれた文書が、いまの文書でなければ、どこにも入らない。 */
export const isRecordedInto = ({ recording, document }: View, at: Slot): boolean =>
  recording?.document === document && recording.track === at.track && recording.scene === at.scene;
