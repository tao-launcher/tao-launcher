import assert from "node:assert/strict";
import test from "node:test";
import { splitHighlight } from "../src/types.ts";

test("highlights ascii case-insensitively", () => {
  assert.deepEqual(splitHighlight("Report.pdf", "report"), [
    { text: "Report", matched: true },
    { text: ".pdf", matched: false },
  ]);
});

test("maps unicode case folding back to original code units", () => {
  // "İ".toLowerCase() expands to two UTF-16 code units ("i" + combining dot).
  assert.deepEqual(splitHighlight("İstanbul.pdf", "stan"), [
    { text: "İ", matched: false },
    { text: "stan", matched: true },
    { text: "bul.pdf", matched: false },
  ]);
});

test("leaves text unmatched when the query is absent", () => {
  assert.deepEqual(splitHighlight("Notes.md", "xyz"), [
    { text: "Notes.md", matched: false },
  ]);
});

test("applies contextual lowercase mappings to the full text and query", () => {
  assert.deepEqual(splitHighlight("ΣΟΣ", "ΣΟΣ"), [{ text: "ΣΟΣ", matched: true }]);
  assert.deepEqual(splitHighlight("İ ΣΟΣ", "ΣΟΣ"), [
    { text: "İ ", matched: false },
    { text: "ΣΟΣ", matched: true },
  ]);
});
