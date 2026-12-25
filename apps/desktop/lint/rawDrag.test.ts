// lint/rawDrag.ts のルールが、掴むフックを通らないドラッグを止めること。
import { RuleTester } from "oxlint/plugins-dev";
import { describe, it } from "vitest";
import plugin from "./aoto-plugin";

RuleTester.describe = (name, run) => {
  describe(name, run);
};
RuleTester.it = (name, run) => {
  it(name, run);
};

const tester = new RuleTester({ languageOptions: { sourceType: "module", parserOptions: { lang: "tsx" } } });
const found = plugin.rules["no-raw-drag"];
if (!found) throw new Error("aoto/no-raw-drag というルールはありません");

const raw = (code: string, ...names: string[]) => ({
  code,
  errors: names.map((name) => ({ messageId: "raw", data: { name } })),
});

tester.run("no-raw-drag", found, {
  valid: [
    // 押すことと、フックが返した handlers を渡すことは、どこでもよい。
    "const a = <div onPointerDown={begin} {...handlers} />;",
    "const a = <button onClick={f} onMouseEnter={g} />;",
    'window.addEventListener("blur", f);',
    'element.addEventListener("wheel", f, { passive: false });',
    "interface Handlers { onPointerMove: () => void }",
  ],
  invalid: [
    raw("const a = <div onPointerMove={f} />;", "onPointerMove"),
    raw("const a = <div onPointerUpCapture={f} />;", "onPointerUpCapture"),
    raw("const a = <div onLostPointerCapture={f} />;", "onLostPointerCapture"),
    raw("const a = <div onMouseMove={f} onMouseUp={g} />;", "onMouseMove", "onMouseUp"),
    raw("const a = <div onTouchEnd={f} />;", "onTouchEnd"),
    raw("return { handlers: { onPointerMove, onPointerCancel: end } };", "onPointerMove", "onPointerCancel"),
    raw('element["onpointermove"] = f;', "onpointermove"),
    raw("e.currentTarget.setPointerCapture(e.pointerId);", "setPointerCapture"),
    raw("const { element } = held; element.releasePointerCapture(1);", "releasePointerCapture"),
    raw('window.addEventListener("pointermove", f);', "pointermove"),
    raw('const UP = "mouseup"; addEventListener(UP, f);', "mouseup"),
  ],
});
