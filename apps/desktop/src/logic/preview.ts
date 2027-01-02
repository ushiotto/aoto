// 見つけた音を、取り込む前に聞くこと (試し聞き)。鳴らすのはアプリで、ここは、頼みの組み立てと、状態の言い方だけ。React にも Tauri にも依存しない。
import type { AudioStatus, Preview, PreviewMeter, PreviewSound, SoundEntry, View } from "../types";
import { refusedWhy, type FoundWhy } from "./foundWhy";
import type { OutsideRequest } from "./request";
import type { Direction } from "./trackCommands";
import { placeText } from "./transport";

/** 矢印で選び替えるのが止まってから、鳴らすまで (ミリ秒)。押したままのあいだに、音の頭だけが続けて鳴らないように。 */
export const REST_MS = 120;
/** 大きさの範囲 (dB。`aoto_ipc::PreviewSettings::LEVELS`) と、ボタン 1 回ぶん。 */
const LEVELS = { min: -70, max: 0, step: 3 };

type Sound = Pick<SoundEntry, "path" | "seen">;

/** この画面から、最後に鳴らすと頼んだ音。 */
export interface Asked extends Sound {
  /** 0 dB を超えても、そのまま鳴らすと頼んだ。 */
  over: boolean;
  /** 頼んだときの、最後の試し聞きの番号。これより前のものが大きすぎたことは、この頼みの答えではない。 */
  after: number | null;
  /** 頼んだ時刻 (ミリ秒)。 */
  at: number;
  /** 断られたなら、そのわけ。 */
  why: FoundWhy | null;
}

export const isSame = (one: Sound, other: Sound): boolean => one.path === other.path && one.seen === other.seen;

export const SOUND_STOP: OutsideRequest = { op: "sound_stop" };
export const playRequest = ({ path, seen }: Sound, over: boolean): OutsideRequest => ({
  op: "sound_play",
  path,
  seen,
  over,
});

const GOING: ReadonlySet<PreviewSound["state"]> = new Set(["reading", "waiting", "playing"]);
const isGoing = (sound: PreviewSound | null): boolean => sound !== null && GOING.has(sound.state);

/** 最後の試し聞きが `path` の音なら、それ。 */
const heardAt = ({ sound }: Preview, path: string): PreviewSound | null => (sound?.path === path ? sound : null);

/** `path` の音から離れるときに送るもの。鳴っていなければ null: ほかの音 (次に選んだ音) は止めない。 */
export const leaving = ({ preview }: AudioStatus, path: string): OutsideRequest | null =>
  isGoing(heardAt(preview, path)) ? SOUND_STOP : null;

/** 大きさを 1 段動かす。もう端なら null。 */
export function levelStep({ preview: { settings } }: AudioStatus, direction: Direction): OutsideRequest | null {
  const level = Math.max(LEVELS.min, Math.min(LEVELS.max, settings.level_db + direction * LEVELS.step));
  return level === settings.level_db ? null : { op: "sound_play_set", level_db: level };
}

/** 「選んだら鳴らす」を、入れる・切る。 */
export const choosingToggle = ({ preview: { settings } }: AudioStatus): OutsideRequest => ({
  op: "sound_play_set",
  on_choosing: !settings.on_choosing,
});

/** 「曲に合わせる」を、入れる・切る。 */
export const followToggle = ({ preview: { settings } }: AudioStatus): OutsideRequest => ({
  op: "sound_play_set",
  follow_tempo: settings.follow_tempo !== true,
});

/** どの音も、いま鳴らせないわけ。鳴らせるなら null。 */
export function whySilent(
  audio: Pick<AudioStatus, "state"> | null,
  { recording }: Pick<View, "recording">,
): string | null {
  if (recording !== undefined) return "録音しているあいだは、マイクに入らないように、鳴らしません";
  return audio?.state === "running" ? null : "音声の出力が動いていないので、鳴らせません。音声の設定を確かめてください";
}

/** もう 1 度頼めば、0 dB を超えても、そのまま鳴らすか: 大きすぎて止まったと言ったあとに、同じ音を頼むときだけ。 */
const isNextOver = (preview: Preview, sound: Sound, asked: Asked | null): boolean => {
  if (asked?.why !== null || !isSame(asked, sound)) return false;
  const heard = heardAt(preview, sound.path);
  return asked.over || (heard?.state === "too_loud" && heard.turn !== asked.after);
};

/**
 * 続けて 2 度押しただけのものを、「聞いたうえで、もう 1 度」と取り違えない間 (ミリ秒)。もう 1 度押すと、大きすぎて断られた音も
 * そのまま鳴る。ダブルクリックでそうなると、+40 dB のファイルが、断られたことを読む前に鳴ってしまう。
 */
export const TWICE_MS = 600;

/** `sound` を、いま (`at`) 鳴らすと頼む。 */
export const askedFor = (preview: Preview, sound: Sound, asked: Asked | null, at: number): Asked => ({
  path: sound.path,
  seen: sound.seen,
  over: isNextOver(preview, sound, asked) && (asked?.over === true || at - (asked?.at ?? at) >= TWICE_MS),
  after: preview.sound?.turn ?? null,
  at,
  why: null,
});

const signed = (db: number): string => `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;

/** 大きさの文字。 */
export const levelText = ({ settings }: Preview): string => `${String(settings.level_db)} dB`;

/** 名前の横に出す、曲のどこから鳴るか (待っているあいだだけ) と、ここまでに読んだピークと、鳴らしたところまでの 0 dB を超えた値の数と、途切れた回数。`live` は、いま届いているメーター。無ければ null。 */
export function peakText(preview: Preview, path: string, live: PreviewMeter | null): string | null {
  const sound = heardAt(preview, path);
  if (sound === null) return null;
  const { peak_db: peak, samples_over_0db: over, gaps } = live !== null && live.turn === sound.turn ? live : sound;
  const parts = sound.state === "waiting" ? [`${placeText(sound.at)} から鳴ります`] : [];
  if (peak === null) return sound.state === "ended" ? "無音" : (parts[0] ?? null);
  parts.push(`ピーク ${signed(peak)}`);
  if (over > 0) parts.push(`0 dB 超え ${over.toLocaleString("en-US")}`);
  if (gaps > 0) parts.push(`途切れ ${String(gaps)} 回`);
  return parts.join("、");
}

/** 選んでいる音の、ボタンと、下に出す文。 */
export interface Hearing {
  /** 鳴っているか、これから鳴る。 */
  going: boolean;
  /** 止まったわけ・鳴らせなかったわけと、すること。無ければ null。 */
  said: Pick<FoundWhy, "text" | "full"> | null;
}

/** いまの試し聞き (`preview`) を、選んでいる音 (`sound`) のこととして言う。 */
export function hearingOf(preview: Preview, sound: Sound, asked: Asked | null): Hearing {
  const heard = heardAt(preview, sound.path);
  if (heard !== null && isGoing(heard)) return { going: true, said: null };
  if (asked !== null && asked.why !== null) return { going: false, said: asked.why };
  if (heard?.state === "failed") return { going: false, said: refusedWhy(heard.refusal) };
  if (heard?.state !== "too_loud") return { going: false, said: null };
  // ピークは、名前の横に出ている (`peakText`)。
  const stopped = "0 dB を超えるので止めました";
  const text = isNextOver(preview, sound, asked) ? `${stopped}。もう 1 度押すと、このまま鳴らします` : stopped;
  return { going: false, said: { text, full: text } };
}
