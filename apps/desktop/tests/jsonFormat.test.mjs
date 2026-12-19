import assert from "node:assert/strict";
import test from "node:test";
import { formatJson } from "../../../plugins/examples/json-format/format.mjs";

test("formatting and minification preserve numeric literals and duplicate keys", () => {
  const compact = '{"id":9007199254740993,"id":-0,"data":[0.12345678901234567890123,1.00E+400,1e-20]}';
  const pretty = formatJson(compact);
  assert.equal(pretty, [
    "{",
    '  "id": 9007199254740993,',
    '  "id": -0,',
    '  "data": [',
    "    0.12345678901234567890123,",
    "    1.00E+400,",
    "    1e-20",
    "  ]",
    "}",
  ].join("\n"));
  assert.equal(formatJson(pretty, "minify"), compact);
  assert.equal(formatJson("  9007199254740993  "), "9007199254740993");
});

test("only whitespace outside strings changes and invalid JSON is rejected", () => {
  const input = ' { "x": [ " { } \\"x\\": , [] \\\\ \\u0020 ", { }, [ ] ], "2": true } ';
  const compact = '{"x":[" { } \\"x\\": , [] \\\\ \\u0020 ",{},[]],"2":true}';
  assert.equal(formatJson(input, "minify"), compact);
  assert.equal(formatJson(formatJson(input), "minify"), compact);
  assert.throws(() => formatJson('{"x":1,}'), SyntaxError);
});

test("deep nesting cannot allocate an unbounded preview and still minifies", () => {
  const deep = "[".repeat(4000) + "1" + "]".repeat(4000);
  assert.throws(() => formatJson(deep), RangeError);
  assert.equal(formatJson(deep, "minify"), deep);
});
