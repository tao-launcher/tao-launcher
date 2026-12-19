import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("plugin development ports and Vite HMR are restricted to debug loopback sources", () => {
  const config = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
  const { csp, devCsp } = config.app.security;
  const sources = Object.fromEntries(devCsp.split(";").map((directive) => {
    const [name, ...values] = directive.trim().split(/\s+/);
    return [name, values];
  }));
  for (const host of ["localhost", "127.0.0.1"]) {
    for (const name of ["frame-src", "img-src", "connect-src"]) {
      assert.ok(sources[name].includes("http://" + host + ":*"));
    }
    assert.ok(sources["connect-src"].includes("ws://" + host + ":*"));
  }
  assert.ok(sources["img-src"].includes("http://[::1]:*"));
  assert.doesNotMatch(csp, /(?:http|ws):\/\/(?:localhost|127\.0\.0\.1|\[::1\])/);
  assert.match(csp, /frame-src taoplugin:;/);
});
