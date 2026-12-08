/**
 * Node-based frontend tests for BabelPrime Lab static dashboard.
 * Loads contract/adapter without a browser DOM.
 */
import { readFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const __dirname = dirname(fileURLToPath(import.meta.url));
const webRoot = join(__dirname, "..");

function loadScript(name) {
  const code = readFileSync(join(webRoot, "js", name), "utf8");
  const sandbox = { console, globalThis: {} };
  sandbox.globalThis = sandbox;
  sandbox.window = sandbox;
  vm.createContext(sandbox);
  vm.runInContext(code, sandbox, { filename: name });
  return sandbox;
}

let failed = 0;
function assert(cond, msg) {
  if (!cond) {
    failed += 1;
    console.error("FAIL:", msg);
  } else {
    console.log("ok:", msg);
  }
}

assert(existsSync(join(webRoot, "index.html")), "index.html exists");
assert(existsSync(join(webRoot, "css/dashboard.css")), "dashboard.css exists");
for (const f of ["contract.js", "adapter.js", "capabilities.js", "app.js"]) {
  assert(existsSync(join(webRoot, "js", f)), `${f} exists`);
}

const html = readFileSync(join(webRoot, "index.html"), "utf8");
assert(html.includes("data-base="), "index.html declares data-base for Pages base handling");
assert(html.includes("css/dashboard.css"), "relative css path");
assert(html.includes("js/app.js"), "relative js path");
assert(!html.includes('src="/'), "no root-absolute script src");
assert(!html.includes('href="/css'), "no root-absolute css href");

const sandbox = loadScript("contract.js");
vm.runInContext(readFileSync(join(webRoot, "js/adapter.js"), "utf8"), sandbox, {
  filename: "adapter.js",
});

const Contract = sandbox.BabelPrimeContract;
const Adapter = sandbox.BabelPrimeAdapter;

assert(Contract.CONTRACT_ID === "babelprime.lab.v1", "contract id");
assert(Contract.isDecimalOrHexInteger("455839"), "decimal ok");
assert(Contract.isDecimalOrHexInteger("0x6F49F"), "hex ok");
assert(!Contract.isDecimalOrHexInteger(""), "empty rejected");
assert(!Contract.isDecimalOrHexInteger("12ab"), "mixed rejected");

const good = {
  contract_id: Contract.CONTRACT_ID,
  schema_version: Contract.SCHEMA_VERSION,
  kind: "factor",
  input: "455839",
  algorithms: ["trial", "ecm_stage1", "ecm_stage2"],
  seed: 1,
  operation_budget: 1_000_000,
  timeout_ms: 30_000,
  ecm_b1: 20,
  ecm_b2: 800,
  ecm_max_curves: 10,
  checkpoint_path: null,
  execution_target: "native_cli",
};
assert(Contract.validateFactorRequest(good).ok === true, "valid request accepted");
assert(Contract.validateFactorRequest({ ...good, ecm_b2: 10 }).ok === false, "B2 <= B1 rejected");
assert(
  Contract.validateFactorRequest({ ...good, execution_target: "browser_js" }).ok === false,
  "browser_js execution rejected"
);

const staged = Adapter.stageFactorJob({
  input: "455839",
  algorithms: ["trial", "ecm_stage1"],
  seed: 1,
  operation_budget: 1000,
  timeout_ms: 1000,
  ecm_b1: 20,
  ecm_b2: 0,
  ecm_max_curves: 5,
  checkpoint_path: null,
});
assert(staged.ok === true, "stageFactorJob ok");
assert(staged.cli.includes("factor"), "CLI contains factor");
assert(staged.execution_note.includes("native"), "execution note mentions native");

const parsed = Adapter.parseResultText(
  JSON.stringify({
    input: "15",
    completeness: "complete",
    verification_status: "verified",
    factors: [
      { prime: "3", exponent: 1 },
      { prime: "5", exponent: 1 },
    ],
  })
);
assert(parsed.ok === true, "parse result ok");
assert(parsed.summary.factor_count === 2, "two factors");
assert(Adapter.structuralProductCheck(parsed.raw).ok === true, "structural product 3*5=15");
assert(
  Adapter.structuralProductCheck({ input: "15", factors: [{ prime: "3", exponent: 1 }] }).ok ===
    false,
  "incomplete product fails structural check"
);

const capBox = loadScript("capabilities.js");
assert(Array.isArray(capBox.BabelPrimeCapabilities.CAPABILITIES), "capabilities list");
assert(
  capBox.BabelPrimeCapabilities.CAPABILITIES.some(
    (c) => c.id === "ecm_stage2" && c.native === "implemented"
  ),
  "ECM Stage 2 marked implemented natively"
);
assert(
  capBox.BabelPrimeCapabilities.CAPABILITIES.every((c) => c.browser !== "implemented"),
  "no capability claims browser execution of the Rust engine"
);

if (failed) {
  console.error(`\n${failed} failure(s)`);
  process.exit(1);
}
console.log("\nAll frontend tests passed.");
