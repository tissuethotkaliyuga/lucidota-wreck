// Regression tests for REP-15 — the Uint8Array.set(string) entropy
// collapse in initAuthorityKey. Run with: node --test src/authority-key.test.js
//
// Pre-fix behaviour (reproduced in polymath-factory/rep15-repro.mjs): a
// 64-char hex string secret installed 64 bytes over the alphabet {0..9}
// (34 of them zero) instead of the intended 32 key bytes, because
// TypedArray.set coerces string characters via ToNumber. These tests pin
// the fail-closed contract: hex string -> intended bytes; byte shapes ->
// as-is; everything else -> loud throw, nothing installed.
import test from "node:test";
import assert from "node:assert/strict";
import { initAuthorityKey } from "./worker.js";

const HEX = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
const INTENDED = Buffer.from(HEX, "hex"); // 32 bytes

// Mock WASM host mirroring wreck-wasm's install_key bounds
// (empty or >256 bytes -> rc -1). Captures the installed bytes.
function mockWasm() {
  const buffer = new ArrayBuffer(65536);
  let installed = null;
  return {
    memory: { buffer },
    wreck_alloc: () => 1024,
    wreck_free: () => {},
    wreck_init_key: (ptr, len) => {
      if (len === 0 || len > 256) return -1;
      installed = Buffer.from(new Uint8Array(buffer, ptr, len));
      return 0;
    },
    get installed() {
      return installed;
    },
  };
}

test("REP-15: hex string secret installs the intended key bytes", async () => {
  const w = mockWasm();
  await initAuthorityKey(w, { GOVERNOR_KEY: HEX });
  assert.equal(w.installed.length, 32);
  assert.ok(w.installed.equals(INTENDED));
});

test("REP-15: uppercase hex string is accepted and decodes identically", async () => {
  const w = mockWasm();
  await initAuthorityKey(w, { GOVERNOR_KEY: HEX.toUpperCase() });
  assert.ok(w.installed.equals(INTENDED));
});

test("REP-15: Uint8Array secret installs as-is", async () => {
  const w = mockWasm();
  await initAuthorityKey(w, { GOVERNOR_KEY: new Uint8Array(INTENDED) });
  assert.ok(w.installed.equals(INTENDED));
});

test("REP-15: ArrayBuffer secret installs as-is", async () => {
  const w = mockWasm();
  const ab = INTENDED.buffer.slice(INTENDED.byteOffset, INTENDED.byteOffset + INTENDED.length);
  await initAuthorityKey(w, { GOVERNOR_KEY: ab });
  assert.ok(w.installed.equals(INTENDED));
});

test("REP-15: garbage string throws, nothing installed", async () => {
  const w = mockWasm();
  await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: "correct horse battery staple" }), /hex-encoded/);
  assert.equal(w.installed, null);
});

test("REP-15: non-hex characters in a hex-length string throw", async () => {
  const w = mockWasm();
  await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: "zz".repeat(32) }), /hex-encoded/);
  assert.equal(w.installed, null);
});

test("REP-15: odd-length hex string throws", async () => {
  const w = mockWasm();
  await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: HEX.slice(0, 63) }), /hex-encoded/);
  assert.equal(w.installed, null);
});

test("REP-15: empty string throws", async () => {
  const w = mockWasm();
  await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: "" }), /hex-encoded/);
  assert.equal(w.installed, null);
});

test("REP-15: number input throws (pre-fix it coerced silently)", async () => {
  const w = mockWasm();
  await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: 12345 }), /unexpected type/);
  assert.equal(w.installed, null);
});

test("REP-15: plain array input throws (pre-fix .set() accepted it silently)", async () => {
  const w = mockWasm();
  await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: [1, 2, 3] }), /unexpected type/);
  assert.equal(w.installed, null);
});

test("REP-15: null, undefined and object inputs throw", async () => {
  for (const bad of [null, undefined, { key: HEX }]) {
    const w = mockWasm();
    await assert.rejects(() => initAuthorityKey(w, { GOVERNOR_KEY: bad }), /unexpected type/);
    assert.equal(w.installed, null);
  }
});
