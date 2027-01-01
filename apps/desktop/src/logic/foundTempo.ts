// 選んだ音のテンポの文。名前に書いてあれば名前が先で、推定は、違うときだけ並べる。React にも Tauri にも依存しない。
import type { SoundTempo, TempoMatch } from "../types";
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

/** 名前の横に出す文と、ポインターを重ねたときの全文。 */
export function foundTempoText(tempo: FoundTempo): { text: string; title: string } {
  if (tempo.state === "asking") return { text: "テンポ …", title: "波形のあとで、音からテンポを推定する" };
  if (tempo.state === "unasked") return { text: "", title: "" };
  if (tempo.state === "failed") return { text: plain(tempo.why.text), title: plain(tempo.why.full) };
  return { text: brief(tempo.tempo), title: full(tempo.tempo) };
}
