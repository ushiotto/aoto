import type { PresetSteps } from "../hooks/usePresetSteps";
import { useRowWindow } from "../hooks/useRowWindow";
import type { PresetHeading, PresetRow } from "../logic/presetRows";
import { OpButton } from "./OpButton";
import { EditInput } from "./TextFields";

interface Props {
  rows: readonly (PresetHeading | PresetRow)[];
  steps: PresetSteps;
  load: (name: string) => void;
}

/** プリセットの一覧。2,000 個あっても、見えているところの行だけを描く。尋ねているあいだは、触れない。 */
export function PresetRows({ rows, steps, load }: Props) {
  const { box, rows: seen } = useRowWindow<HTMLUListElement>(rows.map(({ height }) => height));
  const { step } = steps;
  return (
    <ul
      {...box}
      className="preset-list"
      aria-label="プリセット"
      inert={step?.do === "replace" || step?.do === "delete"}
    >
      <li aria-hidden="true" style={{ height: seen.before }} />
      {rows.slice(seen.from, seen.to).map((row) =>
        "heading" in row ? (
          <li key={`heading ${row.heading}`} className="preset-heading">
            {row.heading}
          </li>
        ) : (
          <PresetLine key={row.name} row={row} steps={steps} load={load} />
        ),
      )}
      <li aria-hidden="true" style={{ height: seen.after }} />
    </ul>
  );
}

function PresetLine({ row, steps, load }: { row: PresetRow; steps: PresetSteps; load: (name: string) => void }) {
  const { step } = steps;
  return (
    <li data-preset={row.name} className={`preset-row ${row.use}`}>
      {step?.do === "rename" && step.name === row.name ? (
        <EditInput
          className="preset-name"
          label={`${row.label} の新しい名前`}
          text={row.name}
          onCommit={steps.commit}
          onCancel={steps.cancel}
          onLeave={steps.leave}
        />
      ) : (
        <Load row={row} load={load} />
      )}
      <span className="preset-origin">{row.factory ? "aoto" : "自分"}</span>
      {row.editable && <Edit row={row} steps={steps} />}
    </li>
  );
}

/** 読み上げの名前のうしろ: 当てるか、なぜ当てられないか。 */
const SPOKEN = { fits: " を当てる", misplaced: " はここでは使えません: ", broken: " は当てられません: " } as const;

/** 当てるボタン。当てられないものは、押せず、理由が出る。 */
function Load({ row, load }: { row: PresetRow; load: (name: string) => void }) {
  const { name, label, detail, use, why } = row;
  // 自分のものに、aoto のものと同じ名前を付けてあっても、聞き分けられる。
  const spoken = row.factory ? `aoto の ${label}` : label;
  return (
    <OpButton
      operation="preset_load"
      className="preset-load"
      aria-label={`${spoken}${SPOKEN[use]}${why}`}
      title={[label, detail, why].filter((text) => text !== "").join("\n")}
      disabled={use !== "fits"}
      onClick={(event) => {
        // ダブルクリックの 2 打目で、もう 1 段当てない。
        if (event.detail <= 1) load(name);
      }}
    >
      <strong className="fit preset-label">{label}</strong>
      {use === "broken" ? <span className="preset-why">{why}</span> : <span className="fit dim">{detail}</span>}
    </OpButton>
  );
}

/** 自分のプリセットの、名前を変える・消すボタン。 */
function Edit({ row: { name, label }, steps }: { row: PresetRow; steps: PresetSteps }) {
  return (
    <>
      <OpButton
        operation="preset_rename"
        aria-label={`${label} の名前を変える`}
        title="名前を変える"
        onClick={() => {
          steps.rename(name);
        }}
      >
        Ren
      </OpButton>
      <OpButton
        operation="preset_delete"
        aria-label={`${label} を消す`}
        title="ライブラリから消す (尋ねてから)"
        onClick={() => {
          steps.remove(name);
        }}
      >
        ×
      </OpButton>
    </>
  );
}
