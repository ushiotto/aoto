import {
  FORMATS,
  parsePeak,
  parseSeconds,
  RATES,
  rounds,
  TAILS,
  type ExportChoices,
  type Rate,
} from "../logic/exportOrder";
import type { ExportFormat, View } from "../types";
import { Choice } from "./Choice";
import { NumberField } from "./NumberField";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  choices: ExportChoices;
  choose: (change: Partial<ExportChoices>) => void;
}

const TAIL_NAMES = { none: "付けない", silent: "鳴り終わるまで", seconds: "秒数を決める" } as const;
const FORMAT_NAMES: Readonly<Record<ExportFormat, string>> = {
  f32: "32 bit float",
  i24: "24 bit",
  i16: "16 bit",
};
const RATE_NAMES: Readonly<Record<Rate, string>> = {
  "44100": "44.1 kHz",
  "48000": "48 kHz",
  "88200": "88.2 kHz",
  "96000": "96 kHz",
};

/** 終わりのあとに、余韻を付けるか。 */
export function ExportTailFields({ view, choices, choose }: Props) {
  return (
    <div className="export-row">
      <span className="dim">余韻</span>
      <Choice
        label="余韻"
        value={choices.tail}
        options={TAILS}
        labels={TAIL_NAMES}
        onChange={(tail) => {
          choose({ tail });
        }}
      />
      {choices.tail === "seconds" && (
        <NumberField
          label="余韻の長さ"
          unit="秒"
          value={choices.seconds}
          view={view}
          parse={parseSeconds}
          onChange={(seconds) => {
            choose({ seconds });
          }}
        />
      )}
      {choices.tail === "silent" && (
        <NumberField
          label="余韻の上限"
          unit="秒で切る (鳴りやまないとき)"
          value={choices.limit}
          view={view}
          parse={parseSeconds}
          onChange={(limit) => {
            choose({ limit });
          }}
        />
      )}
    </div>
  );
}

/** トラックごとのファイル (ステム) も書くか。 */
export function ExportStems({ choices, choose }: Omit<Props, "view">) {
  return (
    <div className="export-row">
      <span className="dim">ファイル</span>
      <OpButton
        operation="export_stems"
        className={choices.stems ? "on" : undefined}
        aria-pressed={choices.stems}
        onClick={() => {
          choose({ stems: !choices.stems });
        }}
      >
        トラックごとにも分ける
      </OpButton>
      {choices.stems && <span className="dim">新しいフォルダに、ミックスと、長さのそろったファイルを入れます</span>}
    </div>
  );
}

/** 大きさをそろえるか。 */
export function ExportLevel({ view, choices, choose }: Props) {
  return (
    <div className="export-row">
      <span className="dim">大きさ</span>
      <OpButton
        operation="export_normalize"
        className={choices.normalize ? "on" : undefined}
        aria-pressed={choices.normalize}
        onClick={() => {
          choose({ normalize: !choices.normalize });
        }}
      >
        ピークをそろえる
      </OpButton>
      {choices.normalize && (
        <NumberField
          label="そろえるピーク"
          unit="dB (2 度鳴らすので、時間は倍)"
          value={choices.peak}
          view={view}
          parse={parsePeak}
          onChange={(peak) => {
            choose({ peak });
          }}
        />
      )}
    </div>
  );
}

/** ファイルの形と、メトロノーム。 */
export function ExportShape({ choices, rate, choose }: Omit<Props, "view"> & { rate: Rate }) {
  return (
    <div className="export-row">
      <span className="dim">形式</span>
      <Choice
        label="形式"
        value={choices.format}
        options={FORMATS}
        labels={FORMAT_NAMES}
        onChange={(format) => {
          choose({ format });
        }}
      />
      <Choice
        label="書き出すサンプルレート"
        value={rate}
        options={RATES}
        labels={RATE_NAMES}
        onChange={(chosen) => {
          choose({ rate: chosen });
        }}
      />
      <OpButton
        operation="export_click"
        className={choices.click ? "on" : undefined}
        aria-pressed={choices.click}
        onClick={() => {
          choose({ click: !choices.click });
        }}
      >
        メトロノームも入れる
      </OpButton>
      {rounds(choices.format) && (
        <OpButton
          operation="export_dither"
          className={choices.dither ? "on" : undefined}
          aria-pressed={choices.dither}
          onClick={() => {
            choose({ dither: !choices.dither });
          }}
        >
          ディザー
        </OpButton>
      )}
    </div>
  );
}
