import { expect, test } from "vitest";
import { plain } from "./plainText";

test("line breaks and characters that turn the text are marked, one by one", () => {
  expect(plain("a\nb\tc\u202Ed\u2066e\u2028f")).toBe("a⟨U+000A⟩b⟨U+0009⟩c⟨U+202E⟩d⟨U+2066⟩e⟨U+2028⟩f");
  expect(plain("a\u0000\u0000b")).toBe("a⟨U+0000⟩⟨U+0000⟩b");
});

test("everything that can be seen stays, emoji that are joined too", () => {
  for (const text of ["", "Kick 01.wav", "音\u3000素材", "が", "👨‍👩‍👧 мир.wav", "a:b"]) expect(plain(text)).toBe(text);
});
