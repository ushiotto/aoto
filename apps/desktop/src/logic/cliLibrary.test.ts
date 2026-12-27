import { expect, test } from "vitest";
import { isLibraryRequest, libraryLine } from "./cliLibrary";

test("a search shows only what was asked for, and a negative number is not read as an option", () => {
  expect(libraryLine({ op: "sound_search", words: "" })).toBe("aoto --live sound-search");
  expect(libraryLine({ op: "sound_search", words: "deep kick", min_seconds: -1, channels: 2, after: "3-0a" })).toBe(
    "aoto --live sound-search --min-seconds=-1 --channels=2 --after=3-0a 'deep kick'",
  );
});

test("only the requests about things outside the document are lines of the library", () => {
  expect(isLibraryRequest({ op: "sound_scan" })).toBe(true);
  expect(isLibraryRequest({ op: "library_set", folder: null })).toBe(true);
  expect(isLibraryRequest({ op: "sample_outline", asset: 1 })).toBe(false);
});
