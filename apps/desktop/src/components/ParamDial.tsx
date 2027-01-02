import { useBound } from "../hooks/useBound";
import { useLanding } from "../hooks/useLanding";
import { sameHeld, type Held } from "../logic/held";
import { resetKnobs, setKnob, type KnobAction } from "../logic/knobAction";
import { editText, parseParam } from "../logic/paramValue";
import { Knob, type Shown } from "./Knob";
import { EditInput } from "./TextFields";

interface Props extends Shown {
  run: (action: KnobAction) => void;
}

/** 打ちかけ: 何に対してか、はじめに欄に入れる値 (つまみが見せていた値)。 */
interface Typing {
  held: Held;
  from: number;
}

/**
 * 数の値のつまみ。どのデバイスの、どの数も、センドの量も、これ 1 つで動かす。
 *
 * 打ちかけのあいだに、鳴らす音が替わったら、打ちかけは捨てる (別の音には当てない)。
 * 左右にドラッグ (⇧ で細かく)、矢印 (⇧ で細かく)、ダブルクリックか Enter で値を打つ、⌥ クリックか Delete で既定値に戻す。
 */
export function ParamDial({ param, caption, value, turning, label, map, drift, run }: Props) {
  const { held } = turning;
  const { root, land } = useLanding<HTMLDivElement, null>((knob) => knob);
  // 打ち込みは、はじめたときに見ていたものに対してだけのもの。
  const [typing, setTyping] = useBound<Typing>((begun) => (sameHeld(begun.held, held, [param]) ? begun : null));
  if (typing !== null) {
    const leave = () => {
      setTyping(null);
    };
    // 打ち終えた・やめたら、フォーカスはつまみに戻る。
    const end = () => {
      leave();
      land(null);
    };
    return (
      <div className="dial typing">
        <span className="dial-name">{caption}</span>
        <EditInput
          className="dial-input"
          label={`${label} の新しい値`}
          text={editText(param, typing.from)}
          onCancel={end}
          onLeave={leave}
          onCommit={(typed) => {
            end();
            const next = parseParam(param, typed);
            if (next !== null) run(setKnob(typing.held, param, next));
          }}
        />
      </div>
    );
  }
  return (
    <Knob
      ref={root}
      param={param}
      caption={caption}
      value={value}
      label={label}
      map={map}
      drift={drift}
      turning={turning}
      edit={(from) => {
        setTyping({ held, from });
      }}
      reset={() => {
        run(resetKnobs(held, [param]));
      }}
    />
  );
}
