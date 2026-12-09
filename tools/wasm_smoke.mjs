// Minimal C-ABI smoke test: validate + solve through WebAssembly.
import { readFile } from "node:fs/promises";

const wasmPath = new URL(
  "../target/wasm32-unknown-unknown/release/tl_wasm.wasm",
  import.meta.url,
);
const irPath = new URL("../examples/demo_board.json", import.meta.url);

const bytes = await readFile(wasmPath);
const { instance } = await WebAssembly.instantiate(bytes, {});
const ex = instance.exports;
const memory = () => new Uint8Array(ex.memory.buffer);
const encoder = new TextEncoder();
const decoder = new TextDecoder();

function call(fn, text) {
  const input = encoder.encode(text);
  const inPtr = ex.tl_alloc(input.length);
  memory().set(input, inPtr);
  const outPtr = fn(inPtr, input.length);
  const outLen = ex.tl_last_len();
  const output = decoder.decode(memory().subarray(outPtr, outPtr + outLen));
  ex.tl_free(inPtr, input.length);
  ex.tl_free(outPtr, outLen);
  return JSON.parse(output);
}

const ir = await readFile(irPath, "utf8");
const validation = call(ex.tl_validate_json, ir);
if (!validation.valid) {
  console.error("validation failed", validation.errors);
  process.exit(1);
}
const result = call(ex.tl_solve_json, ir);
if (!result.schema || result.schema !== "thermal-ir/result/v1") {
  console.error("unexpected result", result);
  process.exit(1);
}
console.log(
  `wasm ok: quality=${result.quality} Tmax=${result.summary.t_max_c.toFixed(2)} ` +
    `Tj=${result.summary.max_tj_c.toFixed(2)} balance=${result.energy.balance_pct.toFixed(6)} ` +
    `iter=${result.convergence.iterations} bytes=${bytes.length}`,
);
