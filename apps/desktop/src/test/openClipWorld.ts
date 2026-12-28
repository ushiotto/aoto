// 開いているクリップの中身 (src/logic/openClip.ts) の試しの土台: 本物の持ち主と状態機械と、答えをいつ・どの順に返すかを試しが決めるアプリ役。
import { createOpenClip } from "../logic/openClip";
import type { Outcome } from "../logic/refusal";
import { INITIAL_SESSION, sessionReducer, type SessionEvent } from "../logic/session";
import { openClip } from "../logic/slots";
import type { Clip, ClipId, View } from "../types";
import { clipOf, REFUSED } from "./appRole";
import { tick } from "./closeHarness";
import { clip, note, project, track, view } from "./fixtures";
import { contentIn, createOpened } from "./summary";

const IDS: readonly ClipId[] = [50, 51, 52];
const SLOTS = IDS.map((id) => ({ track: 10, scene: id - 49 }));
const SCENES = IDS.map((id) => ({ id: id - 49, name: `S${id}` }));

type Fate = "answered" | "refused" | "lost";
function fateOf(which: number): Fate {
  if (which < 64) return "refused";
  return which < 68 ? "lost" : "answered";
}

/** 出どころの同じ、次々に替わる文書。クリップの ID は、どの文書でも同じ。 */
interface AppState {
  generation: number;
  revision: number;
  sequence: number;
  /** クリップごとの、中身の版。 */
  versions: readonly number[];
}
const START: AppState = { generation: 1, revision: 0, sequence: 0, versions: [0, 0, 0] };

/** どの文書の、どのクリップの、いつの中身かが、ノートを見れば分かる。 */
const clipAt = ({ generation, versions }: AppState, row: number): Clip => {
  const id = IDS[row] ?? 0;
  return clip({ id, notes: [note({ id: 1000 * generation + (versions[row] ?? 0) + 1, pitch: id })] });
};
const viewOf = (state: AppState): View =>
  view({
    document: `a.${state.generation}`,
    revision: state.revision,
    sequence: String(state.sequence),
    project: project({ tracks: [track({ clips: IDS.map((_, row) => clipAt(state, row)) })], scenes: SCENES }, null),
  });

export function openClipWorld() {
  const problems: string[] = [];
  const counts = { asked: 0, refused: 0, lost: 0, lateShown: 0, kept: 0 };
  let app = START;
  const opened = createOpened();
  const wire: { id: ClipId; resolve: (outcome: Outcome) => void; read: Outcome | null }[] = [];
  const timers = new Set<() => void>();
  /** 画面にまだ届いていない表示。 */
  const news: View[] = [];
  let state = sessionReducer(INITIAL_SESSION, { kind: "loaded", view: opened.show(viewOf(app)) });

  const owner = createOpenClip({
    read: (request) => {
      counts.asked += 1;
      const id = clipOf(request) ?? 0;
      return new Promise((resolve) => {
        wire.push({ id, resolve, read: null });
      });
    },
    after: (_, run) => {
      timers.add(run);
      return () => {
        timers.delete(run);
      };
    },
    opened: (read) => {
      emit({ kind: "opened", view: read });
    },
    unread: (why) => {
      emit({ kind: "unopened", why });
    },
  });
  const isShown = () => {
    const { view: shown, selected } = state;
    const at = shown && openClip(shown.project, selected)?.clip.id;
    return at !== null && at !== undefined && shown?.project.open?.id === at;
  };
  const truth = () => {
    const at = state.view && openClip(state.view.project, state.selected)?.clip.id;
    return at !== null && at !== undefined && state.view !== null
      ? JSON.stringify([state.view.document, contentIn(state.view.project, at)])
      : null;
  };
  function emit(event: SessionEvent) {
    const before = isShown() ? truth() : null;
    state = sessionReducer(state, event);
    const open = state.view?.project.open;
    // 出ている中身は、いつも、その表示の、そのクリップのもの。
    if (state.view && open && JSON.stringify(open) !== JSON.stringify(contentIn(state.view.project, open.id)))
      problems.push(`clip ${open.id} is shown with notes of another state`);
    // 出ていて、変わっていない中身は、何が届いても消えない。
    if (before !== null && truth() === before) {
      counts.kept += 1;
      if (!isShown()) problems.push(`the content disappeared with ${event.kind}, though it had not changed`);
    }
    owner.want(state.view, state.selected);
  }

  const world = {
    problems,
    counts,
    select(at: number) {
      const slot = SLOTS[at % SLOTS.length];
      if (slot !== undefined) emit({ kind: "selected", at: slot });
    },
    /** アプリの状態が変わる。`row` があれば、そのクリップの中身も。`swap` なら、次の文書になる。知らせは、あとで届く。 */
    change(row: number | null, swap = false) {
      const { generation, revision, sequence, versions } = app;
      app = {
        generation: generation + (swap ? 1 : 0),
        revision: swap ? 0 : revision + 1,
        sequence: sequence + 1,
        versions: versions.map((version, at) => (at === row ? version + 1 : version)),
      };
      news.push(opened.show(viewOf(app)));
    },
    /** 届いていない表示を 1 つ届ける (順番は、入れ替わることがある)。 */
    hear(at: number) {
      const [heard] = news.splice(at % Math.max(1, news.length), 1);
      if (heard !== undefined) emit({ kind: "external", view: owner.seen(heard), request: { op: "show" } });
    },
    /** 待っている読みに、アプリが、そのときの中身で答える (届くのは、{@link world.deliver} のとき)。 */
    serve(at: number) {
      const one = wire[at % Math.max(1, wire.length)];
      if (one !== undefined) one.read ??= opened.read(viewOf(app), one.id);
    },
    async deliver(at: number, fate: Fate = "answered") {
      const [one] = wire.splice(at % Math.max(1, wire.length), 1);
      if (one === undefined) return;
      if (fate !== "answered") counts[fate] += 1;
      if (one.read?.ok === true && one.read.view.revision !== state.view?.revision) counts.lateShown += 1;
      if (fate !== "lost") one.resolve(fate === "answered" ? (one.read ?? REFUSED) : REFUSED);
      await tick();
    },
    /** 待っていた時がたつ。 */
    async wait() {
      const due = Array.from(timers);
      for (const run of due) if (timers.delete(run)) run();
      await tick();
    },
    /** でたらめに 1 つ起こす。`pick(n)` は、0 以上 n 未満の整数。 */
    async happen(pick: (sides: number) => number) {
      const which = pick(100);
      if (which < 20) world.select(pick(3));
      else if (which < 38) world.change(which < 30 ? pick(3) : null, which < 22);
      else if (which < 60) world.serve(pick(4));
      else if (which < 82) await world.deliver(pick(4), fateOf(which));
      else if (which < 86) await world.wait();
      else world.hear(pick(3));
    },
    /** 静かになるまで、すべてを届ける。終わりには、選んでいるクリップの、いまの中身が出ている。 */
    async settle() {
      for (let turn = 0; turn < 80 && (news.length > 0 || wire.length > 0 || timers.size > 0); turn += 1) {
        world.serve(0);
        // oxlint-disable-next-line no-await-in-loop -- 1 つずつ届ける
        await world.deliver(0);
        world.hear(0);
        // oxlint-disable-next-line no-await-in-loop -- 届くものが無くなってから、時を進める
        if (news.length === 0 && wire.length === 0) await world.wait();
      }
      if (timers.size > 0) problems.push("it never stops reading");
      if (state.view?.sequence !== String(app.sequence)) problems.push("the screen does not show the newest state");
      if (state.selected !== null && !isShown()) problems.push("the content of the open clip never came");
    },
  };
  return world;
}
