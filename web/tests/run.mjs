/**
 * Node-based frontend tests for BabelPrime Lab static dashboard.
 */
import { readFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const __dirname = dirname(fileURLToPath(import.meta.url));
const webRoot = join(__dirname, "..");

function loadScript(name) {
  const code = readFileSync(join(webRoot, "js", name), "utf8");
  const sandbox = {
    console,
    globalThis: {},
    document: {
      createElement: () => ({
        className: "",
        textContent: "",
        appendChild() {},
      }),
    },
  };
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
assert(html.includes("data-base="), "index.html declares data-base");
assert(html.includes("css/dashboard.css"), "relative css path");
assert(html.includes("js/app.js"), "relative js path");
assert(!html.includes('src="/'), "no root-absolute script src");
assert(html.includes("enable_ecm"), "explicit enable_ecm control");
assert(html.includes("Interest tags"), "interest tags legend present");
assert(html.includes("fixed pipeline"), "pipeline description present");

const appJs = readFileSync(join(webRoot, "js/app.js"), "utf8");
assert(!/innerHTML\s*=/.test(appJs), "app.js must not assign innerHTML");
const adapterJs = readFileSync(join(webRoot, "js/adapter.js"), "utf8");
assert(!/innerHTML\s*=/.test(adapterJs), "adapter.js must not assign innerHTML");

const sandbox = loadScript("contract.js");
vm.runInContext(readFileSync(join(webRoot, "js/adapter.js"), "utf8"), sandbox, {
  filename: "adapter.js",
});
const Contract = sandbox.BabelPrimeContract;
const Adapter = sandbox.BabelPrimeAdapter;

assert(Contract.CONTRACT_ID === "babelprime.lab.v1", "contract id");
assert(Contract.isSafeInt(1), "safe int");
assert(!Contract.isSafeInt(1.5), "reject float");
assert(!Contract.isSafeInt(Number.MAX_SAFE_INTEGER + 1), "reject unsafe int");

const good = {
  contract_id: Contract.CONTRACT_ID,
  schema_version: Contract.SCHEMA_VERSION,
  kind: "factor",
  input: "455839",
  enable_ecm: true,
  algorithms_interest: ["trial", "ecm_stage1", "ecm_stage2"],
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
assert(Contract.validateFactorRequest({ ...good, seed: 1.5 }).ok === false, "non-integer seed rejected");
assert(Contract.validateFactorRequest({ ...good, ecm_b1: 0 }).ok === false, "ecm_b1 0 rejected");
assert(
  Contract.validateFactorRequest({ ...good, enable_ecm: false, ecm_b2: 100 }).ok === false,
  "B2 without ECM rejected"
);

const staged = Adapter.stageFactorJob({
  input: "455839",
  algorithms_interest: ["trial", "ecm_stage1"],
  enable_ecm: true,
  seed: 1,
  operation_budget: 1000,
  timeout_ms: 1000,
  ecm_b1: 20,
  ecm_b2: 0,
  ecm_max_curves: 5,
  checkpoint_path: null,
});
assert(staged.ok === true, "stageFactorJob ok");
assert(staged.cli.includes("--ecm true"), "CLI includes --ecm true");
assert(staged.request.enable_ecm === true, "request.enable_ecm true");
assert(staged.execution_note.includes("fixed pipeline"), "notes fixed pipeline");

const stagedOff = Adapter.stageFactorJob({
  input: "15",
  algorithms_interest: ["trial"],
  enable_ecm: false,
  seed: 1,
  operation_budget: 1000,
  timeout_ms: 1000,
  ecm_b1: 20,
  ecm_b2: 0,
  ecm_max_curves: 5,
  checkpoint_path: null,
});
assert(stagedOff.ok === true, "ECM off job ok");
assert(stagedOff.cli.includes("--ecm false"), "CLI includes --ecm false");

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
assert(Adapter.structuralProductCheck(parsed.raw).ok === true, "3*5=15");

const empty = Adapter.structuralProductCheck({ input: "15", factors: [] });
assert(empty.ok === false, "empty factors not success");
assert(empty.status === "unverified", "empty factors unverified");

const badExp = Adapter.structuralProductCheck({
  input: "9",
  factors: [{ prime: "3", exponent: 0 }],
});
assert(badExp.ok === false, "exponent 0 rejected");

const badExpF = Adapter.structuralProductCheck({
  input: "9",
  factors: [{ prime: "3", exponent: 1.5 }],
});
assert(badExpF.ok === false, "non-integer exponent rejected");

const injected = Adapter.parseResultText(
  JSON.stringify({
    input: "15",
    completeness: "<img src=x onerror=alert(1)>",
    verification_status: "<script>alert(1)</script>",
    factors: [
      { prime: "3", exponent: 1 },
      { prime: "5", exponent: 1 },
    ],
  })
);
assert(injected.ok === true, "parse injection payload as data");
assert(injected.summary.completeness.includes("<img"), "completeness preserved as plain text data");
assert(Adapter.structuralProductCheck(injected.raw).ok === true, "injection does not break product");

const capBox = loadScript("capabilities.js");
assert(Array.isArray(capBox.BabelPrimeCapabilities.CAPABILITIES), "capabilities list");
assert(
  capBox.BabelPrimeCapabilities.CAPABILITIES.every((c) => c.browser !== "implemented"),
  "no browser-executed engine claims"
);

const pages = readFileSync(join(webRoot, "../.github/workflows/pages.yml"), "utf8");
assert(pages.includes("pull_request"), "Pages workflow runs on pull_request");
assert(!pages.includes("|| true"), "no || true in Pages workflow");
assert(pages.includes("github.ref == 'refs/heads/main'"), "deploy/artifact gated on refs/heads/main");
const deploySection = pages.split(/\n  deploy:/)[1] || "";
const deployIfLine = (deploySection.split("\n").find((l) => l.trim().startsWith("if:")) || "").trim();
assert(deployIfLine.includes("github.ref == 'refs/heads/main'"), "deploy job if requires main");
assert(
  deployIfLine === "if: github.ref == 'refs/heads/main'",
  "deploy if must be exactly main-only (got: " + deployIfLine + ")"
);
assert(!deployIfLine.includes("workflow_dispatch"), "deploy if must not special-case workflow_dispatch");
assert(pages.includes("pages: write"), "pages: write present");
assert(pages.includes("id-token: write"), "id-token: write present");
const buildSection = pages.split(/\n  build:/)[1].split(/\n  deploy:/)[0];
assert(buildSection.includes("contents: read"), "build has contents: read");
assert(!buildSection.includes("pages: write"), "build must not have pages: write");
assert(!buildSection.includes("id-token: write"), "build must not have id-token: write");
assert(deploySection.includes("pages: write"), "deploy has pages: write");
assert(deploySection.includes("id-token: write"), "deploy has id-token: write");
function wouldDeploy(ref, eventName) {
  void eventName;
  return ref === "refs/heads/main";
}
assert(wouldDeploy("refs/heads/main", "push") === true, "main push deploys");
assert(wouldDeploy("refs/heads/main", "workflow_dispatch") === true, "main dispatch deploys");
assert(
  wouldDeploy("refs/heads/feat/babelprime-lab-dashboard", "workflow_dispatch") === false,
  "feature-branch workflow_dispatch must not deploy"
);
assert(wouldDeploy("refs/heads/feat/anything", "push") === false, "feature-branch push must not deploy");
assert(wouldDeploy("refs/pull/5/merge", "pull_request") === false, "PR must not deploy");

if (failed) {
  console.error(`\n${failed} failure(s)`);
  process.exit(1);
}
console.log("\nAll frontend tests passed.\n");
