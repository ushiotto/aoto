// lint/operations.ts のルールが、登録簿を通らないキーのリスナーとボタンを止めること。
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

function rule(name: string) {
  const found = plugin.rules[name];
  if (!found) throw new Error(`aoto/${name} というルールはありません`);
  return found;
}

const listener = (code: string, count = 1) => ({
  code,
  errors: Array.from({ length: count }, () => ({ messageId: "listener" })),
});
const unresolved = (code: string) => ({ code, errors: [{ messageId: "unresolved" }] });

tester.run("no-key-listener", rule("no-key-listener"), {
  valid: [
    'window.addEventListener("focusin", f);',
    'const NAME = "blur"; window.addEventListener(NAME, f);',
    'window.removeEventListener("keydown", f);',
    "const a = <button onClick={f} />;",
    "interface Props { onKeyDown: () => void }",
    // ただ 1 つのリスナーがある場所 (src/hooks/useKeyboard.ts)。
    { code: 'window.addEventListener("keydown", f);', options: [{ max: 1 }] },
  ],
  invalid: [
    listener('window.addEventListener("keydown", f);'),
    listener("window.addEventListener(`keyup`, f);"),
    listener('addEventListener("keypress", f);'),
    listener('window["addEventListener"]("keydown", f);'),
    // レビュー (#93) で、正規表現の検査を通り抜けたもの: 名前を定数に入れる。
    listener('const EVENT = "keydown"; window.addEventListener(EVENT, f);'),
    listener('const EVENT = "keydown" as const; function g() { document.addEventListener(EVENT, f); }'),
    listener('const A = "key"; const B = A + "down"; window.addEventListener(B, f);'),
    listener('const A = "key"; window.addEventListener(`${A}down`, f);'),
    listener('const EVENTS = { down: "keydown" }; window.addEventListener(EVENTS.down, f);'),
    listener('window.addEventListener(touch ? "pointerdown" : "keydown", f);'),
    // 名前が、このファイルでは決まらない。
    unresolved('import { EVENT } from "./events"; window.addEventListener(EVENT, f);'),
    unresolved("function on(name: string) { window.addEventListener(name, f); }"),
    unresolved('let name = "blur"; name = "keydown"; window.addEventListener(name, f);'),
    unresolved('for (const name of ["keydown"]) window.addEventListener(name, f);'),
    // 別の名前で呼ぶ。
    { code: "const listen = window.addEventListener; listen(EVENT, f);", errors: [{ messageId: "alias" }] },
    { code: "const { addEventListener: on } = window; on(EVENT, f);", errors: [{ messageId: "alias" }] },
    { code: 'window.addEventListener.call(window, "keydown", f);', errors: [{ messageId: "alias" }] },
    listener("const a = <div onKeyDown={f} />;"),
    listener("const a = <div onKeyUpCapture={f} />;"),
    listener("const props = { onKeyDown: f }; const a = <div {...props} />;"),
    listener("window.onkeydown = f;"),
    // 許された場所でも、2 つめは止める。
    {
      ...listener('window.addEventListener("keydown", f); window.addEventListener("keydown", g);'),
      options: [{ max: 1 }],
    },
  ],
});

const raw = (code: string) => ({ code, errors: [{ messageId: "raw" }] });

tester.run("button-needs-operation", rule("button-needs-operation"), {
  valid: [
    'const a = <OpButton operation="undo" onClick={f}>Undo</OpButton>;',
    "const a = <select onChange={f} />;",
    'const a = <input type="text" />;',
    'const a = <div role="slider" />;',
    'const a = createElement("div");',
    'const Tag = "section"; const a = <Tag />;',
  ],
  invalid: [
    // レビュー (#93) で通り抜けたもの: 設定を閉じて一覧を開く、登録していないボタン。
    raw("const a = <button onClick={() => { showPreferences(false); showShortcuts(true); }}>Both</button>;"),
    raw('const a = <div role="button" tabIndex={0} onClick={f} />;'),
    raw('const a = <div role={"button"} onClick={f} />;'),
    raw('const a = <input type="button" value="Go" />;'),
    raw('const a = <input type="submit" />;'),
    raw('const Tag = "button"; const a = <Tag onClick={f} />;'),
    raw('const Tag = plain ? "div" : "button"; const a = <Tag onClick={f} />;'),
    raw('const a = createElement("button", { onClick: f });'),
    raw('const a = React.createElement("button");'),
  ],
});
