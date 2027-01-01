// 選んだ音のテンポの文。名前に書いてあれば名前が先で、推定は、違うときだけ並べる。React にも Tauri にも依存しない。
import type { Preview, PreviewTempo, SoundTempo, TempoMatch } from "../types";
import { short, unknownText } from "./clipTempo";
import type { FoundTempo } from "./foundOutline";
import { plain } from "./plainText";

const BESIDE: Readonly<Record<Exclude<TempoMatch, "same">, string>> = {
  half: "半分",
  double: "倍",
  different: "違う",
};

/** 名前の横に出す、短い文。 */
function brief({ named_bpm: named, estimate, beside_name: beside }: SoundTempo): string {
  const name = named === undefined ? null : `名前 ${short(named, 2)}`;
  if (estimate.state === "unknown") return name === null ? "テンポ不明" : `${name} BPM`;
  const heard = `聞こえた ${short(estimate.bpm, 1)} BPM`;
  if (name === null) return heard;
  return beside === undefined || beside === "same" ? `${name} BPM` : `${name}、${heard} (${BESIDE[beside]})`;
}

function full({ named_bpm: named, estimate, shape }: SoundTempo): string {
  const name = named === undefined ? [] : [`ファイルの名前では ${short(named, 2)} BPM`];
  if (estimate.state === "unknown") return [...name, unknownText(estimate.why)].join("。");
  const { bpm, first_frame: first, half, double, steady } = estimate;
  return [
    ...name,
    `聞こえたテンポ ${short(bpm, 1)} BPM${steady ? "" : " (ゆれる。平均)"}`,
    first === undefined ? "1 拍めは分からない" : `1 拍め ${short(first / shape.sample_rate, 3)} 秒`,
    `半分は ${short(half, 1)}、倍は ${short(double, 1)} BPM`,
  ].join("。");
}

/** どの速さで鳴らしたか。 */
function paceOf(tempo: PreviewTempo): { text: string; title: string } {
  if (tempo.speed === "followed") {
    const { from, song, by } = tempo;
    const told = by === "name" ? "名前のテンポ" : "聞こえたテンポ";
    const paces = [short(from, 1), short(song, 1)] as const;
    return {
      text: `${paces.join(" → ")} BPM`,
      title: `${told} ${paces[0]} BPM の音を、曲の ${paces[1]} BPM で鳴らした。高さは変わらない`,
    };
  }
  const { why } = tempo;
  return why.reason === "too_long"
    ? { text: "もとの速さ (長すぎる)", title: "長すぎて、曲に合わせられない。もとの速さで鳴らした" }
    : { text: "もとの速さ (テンポ不明)", title: `もとの速さで鳴らした。${unknownText(why.why)}` };
}

/** 名前の横に出す文と、ポインターを重ねたときの全文。 */
export function foundTempoText(tempo: FoundTempo): { text: string; title: string } {
  if (tempo.state === "asking") return { text: "テンポ …", title: "波形のあとで、音からテンポを推定する" };
  if (tempo.state === "unasked") return { text: "", title: "" };
  if (tempo.state === "failed") return { text: plain(tempo.why.text), title: plain(tempo.why.full) };
  return { text: brief(tempo.tempo), title: full(tempo.tempo) };
}

/** 名前の横に出す文: 曲に合わせて鳴らすと頼んだ音なら、その速さ。まだなら、音のテンポ。 */
export function paceText(tempo: FoundTempo, preview: Preview | null, path: string): { text: string; title: string } {
  const own = foundTempoText(tempo);
  const heard =
    preview?.settings.follow_tempo === true && preview.sound?.path === path ? preview.sound.tempo : undefined;
  if (heard === undefined) return own;
  const { text, title } = paceOf(heard);
  return { text, title: own.title === "" ? title : `${title}。${own.title}` };
}
