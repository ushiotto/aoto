// lint/aoto-plugin.ts の各ルールが、止めるべきものを止め、許すべきものを許すこと。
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

/** プラグインからルールを取り出す。名前を間違えたらテストごと失敗させる。 */
function rule(name: string) {
  const found = plugin.rules[name];
  if (!found) throw new Error(`aoto/${name} というルールはありません`);
  return found;
}

tester.run("no-raw-effect", rule("no-raw-effect"), {
  valid: [
    'import { useState } from "react";',
    'import { useEffect } from "some-other-library";',
    'import { useWindowKeydown } from "../hooks/useWindowKeydown"; useWindowKeydown(() => {});',
  ],
  invalid: [
    { code: 'import { useEffect } from "react";', errors: [{ messageId: "raw", data: { name: "useEffect" } }] },
    { code: 'import { useLayoutEffect as later } from "react";', errors: [{ messageId: "raw" }] },
    { code: 'import { useInsertionEffect } from "react";', errors: [{ messageId: "raw" }] },
    { code: 'import * as React from "react"; React.useEffect(() => {}, []);', errors: [{ messageId: "raw" }] },
  ],
});

tester.run("no-handwritten-binding-type", rule("no-handwritten-binding-type"), {
  valid: [
    'import type { Command, Project } from "../types";',
    "interface ClipAt { track: number; scene: number }",
    'type NoteShape = Pick<Note, "pitch" | "start">;',
    'type FileRequest = Exclude<Request, { op: "show" | "dispatch" }>;',
  ],
  invalid: [
    { code: 'type Command = { type: "undo" } | { type: "redo" };', errors: [{ messageId: "duplicate" }] },
    { code: "interface Project { tempo: number }", errors: [{ messageId: "duplicate", data: { name: "Project" } }] },
    { code: "export interface Note { pitch: number }", errors: [{ messageId: "duplicate" }] },
    { code: 'enum Filter { Off = "off" }', errors: [{ messageId: "duplicate" }] },
    {
      code: "export interface View { project: Project; path: string | null; dirty: boolean }",
      errors: [{ messageId: "duplicate", data: { name: "View" } }],
    },
    { code: 'export type Request = { op: "new" } | { op: "show" };', errors: [{ messageId: "duplicate" }] },
    { code: "interface ExternalChange { view: View; request: Request }", errors: [{ messageId: "duplicate" }] },
    { code: "class TempoMap {}", errors: [{ messageId: "duplicate" }] },
  ],
});

tester.run("no-color-outside-css", rule("no-color-outside-css"), {
  valid: [
    'const a = <div className="note" style={{ left: "25%", height: 8, opacity: 0.5 }} />;',
    'const a = <div style={{ "--step": "6.25%" }} />;',
    'const names = ["C", "C#", "D#"]; const title = `#${names.length} of 12`;',
    'const line = "aoto track-add Bass";',
  ],
  invalid: [
    { code: 'const a = <div style={{ color: "var(--accent)" }} />;', errors: [{ messageId: "style" }] },
    { code: "const a = <div style={{ backgroundColor: warn }} />;", errors: [{ messageId: "style" }] },
    { code: "const a = <div style={{ borderRadius: 4 }} />;", errors: [{ messageId: "style" }] },
    { code: 'const accent = "#0038ff";', errors: [{ messageId: "literal", data: { value: "#0038ff" } }] },
    { code: 'const white = "#FFF";', errors: [{ messageId: "literal" }] },
    { code: "const clip = `rgba(0, 56, 255, ${alpha})`;", errors: [{ messageId: "literal" }] },
    { code: 'const a = <div style={{ boxShadow: "0 0 2px hsl(0 0% 0%)" }} />;', errors: 2 },
  ],
});

tester.run("disable-needs-description", rule("disable-needs-description"), {
  valid: [
    "// oxlint-disable-next-line no-console -- 起動時の診断を端末に出すため\nconsole.log(1);",
    "/* eslint-disable no-console -- 生成コードなので直せない */",
    "// lint を止めずに直す、という普通のコメント",
  ],
  invalid: [
    { code: "// oxlint-disable-next-line no-console\nconsole.log(1);", errors: [{ messageId: "missing" }] },
    { code: "// eslint-disable-line", errors: [{ messageId: "missing" }] },
    { code: "/* oxlint-disable */", errors: [{ messageId: "missing" }] },
    { code: "// oxlint-disable-next-line no-console --", errors: [{ messageId: "missing" }] },
  ],
});

tester.run("no-command-literal-in-component", rule("no-command-literal-in-component"), {
  valid: [
    "const a = <button onClick={() => run(stepTempo(project, 1))} />;",
    'emit({ kind: "selected", at });',
    'const input = <input type="text" />; const event = { type: "keydown" };',
  ],
  invalid: [
    {
      code: 'const a = <button onClick={() => run({ type: "tempo_set", bpm: 121 })} />;',
      errors: [{ messageId: "literal", data: { variant: "tempo_set" } }],
    },
    { code: 'const stop = { "type": "track_stop", track: 1 };', errors: [{ messageId: "literal" }] },
  ],
});

tester.run("no-formatting-in-component", rule("no-formatting-in-component"), {
  valid: ["const a = <strong>{formatTempo(project.tempo)}</strong>;", "const a = <span>{String(count)}</span>;"],
  invalid: [
    {
      code: "const a = <strong>{project.tempo.toFixed(2)}</strong>;",
      errors: [{ messageId: "format", data: { name: "toFixed" } }],
    },
    { code: 'const a = <span>{String(n).padStart(2, "0")}</span>;', errors: [{ messageId: "format" }] },
  ],
});
