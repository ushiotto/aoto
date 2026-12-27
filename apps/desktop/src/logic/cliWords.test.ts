import { expect, test } from "vitest";
import { audioWords, quote } from "./cliWords";

test("a word is quoted only when the shell would read it differently", () => {
  expect(["a/b-1.wav", "3/4", "+2"].map((word) => quote(word))).toEqual(["a/b-1.wav", "3/4", "+2"]);
  expect(quote("Main Bass")).toBe("'Main Bass'");
  expect(quote("it's")).toBe("'it'\\''s'");
  expect(quote("a\\b c")).toBe("'a\\b c'");
});

test("only the audio settings that change are written", () => {
  expect(audioWords({ buffer: "default" })).toEqual(["--buffer", "default"]);
  expect(
    audioWords({ device: { id: "USB Audio" }, sample_rate: { hz: 96_000 }, buffer: { frames: 256 }, pair: "3/4" }),
  ).toEqual(["--device", "'USB Audio'", "--sample-rate", "96000", "--buffer", "256", "--channels", "3/4"]);
});

test("characters that cannot be seen are written so that they can", () => {
  expect(quote("a\nb")).toBe(String.raw`$'a\x0ab'`);
  expect(quote("it's \\ \u202Egnp")).toBe(String.raw`$'it\'s \\ \xe2\x80\xaegnp'`);
});
