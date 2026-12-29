// テストのアプリ役が、曲の時間の線を、本物のアプリと同じ形で画面に渡すためのもの: 線は要約にし、点は、読まれた 1 つだけに付ける
// (Rust の `aoto_ipc::Opened` と同じ決まり)。要約にした線は、もとの点を、画面のコードからは見えないところに持ち続ける。
import { nameAt, nameOf } from "../logic/driven";
import type { LinePlace } from "../logic/lineContent";
import type { Outcome } from "../logic/refusal";
import type { LineRequest } from "../logic/request";
import type { HostId } from "../logic/slots";
import type { Envelope, LineDetail, LineSummary, View } from "../types";

const POINTS: unique symbol = Symbol("points");
type Kept = LineSummary & { [POINTS]: Envelope };
const isKept = (line: LineSummary): line is Kept => POINTS in line;
const isWhole = (line: Envelope | LineSummary): line is Envelope => typeof line.points !== "number";

/** 曲の時間の線の要約: 先と、点の数。もう要約なら、そのまま。 */
export function lineOf(line: Envelope | LineSummary): LineSummary {
  if (!isWhole(line)) return line;
  const kept: Kept = { at: 0, target: line.target, points: line.points.length, [POINTS]: line };
  return kept;
}

/** 要約にする前の線。 */
export const wholeLine = (line: LineSummary): Envelope | undefined => (isKept(line) ? line[POINTS] : undefined);

const linesIn = ({ project }: View) => {
  const hosts: { id: HostId; lines?: LineSummary[] }[] = [...project.tracks, { ...project.master, id: "master" }];
  return hosts.flatMap(({ id, lines = [] }) =>
    lines.map((line) => ({ track: id, name: nameOf(id, line.target), line })),
  );
};
const wholeAt = (view: View, name: string): LineDetail | undefined => {
  const own = linesIn(view).find((one) => one.name === name);
  return own && isKept(own.line) ? { track: own.track, line: own.line[POINTS] } : undefined;
};

/** アプリ役が、画面に渡した線の覚え。 */
export function createOpenedLines() {
  let seen: { document: string; at: ReadonlyMap<string, { text: string; at: number }> } | null = null;
  let given: { name: string; at: number } | null = null;
  /** 線に、最後に変わった revision を付けたもの。点は付けない。 */
  const numbered = (view: View): View => {
    const before = seen?.document === view.document ? seen.at : null;
    if (before === null) given = null;
    const at = new Map<string, { text: string; at: number }>();
    const mark = (name: string, line: LineSummary): LineSummary => {
      const text = JSON.stringify(isKept(line) ? line[POINTS] : { ...line, at: 0 });
      const old = before?.get(name);
      const own = { text, at: old?.text === text ? old.at : view.revision };
      at.set(name, own);
      return { ...line, at: own.at };
    };
    const tracks = view.project.tracks.map((track) => ({
      ...track,
      ...(track.lines && { lines: track.lines.map((line) => mark(nameOf(track.id, line.target), line)) }),
    }));
    const { lines } = view.project.master;
    const master = {
      ...view.project.master,
      ...(lines && { lines: lines.map((line) => mark(nameOf("master", line.target), line)) }),
    };
    seen = { document: view.document, at };
    const { open_line: _, ...project } = view.project;
    return { ...view, project: { ...project, tracks, master } };
  };
  const giving = (view: View, name: string): View | null => {
    const at = seen?.at.get(name)?.at;
    const detail = wholeAt(view, name);
    if (at === undefined || detail === undefined) return null;
    given = { name, at };
    return { ...view, project: { ...view.project, open_line: detail } };
  };
  return {
    numbered,
    /** 画面に渡す表示: 点は、最後に読まれた線が、渡したあとに変わったときだけ付く。 */
    show(view: View): View {
      const shown = numbered(view);
      if (given === null || seen?.at.get(given.name)?.at === given.at) return shown;
      return giving(shown, given.name) ?? shown;
    },
    /** 画面が線を読んだ答え: その点を付けた表示。無ければ断る。 */
    read(view: View, asked: LinePlace | LineRequest): Outcome {
      const name = "op" in asked ? nameAt(asked.track, asked.target) : nameOf(asked.track, asked.target);
      const shown = giving(numbered(view), name);
      return shown === null
        ? { ok: false, refusal: { kind: "rejected", message: "no such line" } }
        : { ok: true, view: shown };
    },
  };
}
