/**
 * Versioned JSON contract for BabelPrime Lab.
 * Shared shape for the static dashboard, future native desktop UI, and remote workers.
 * Browser never substitutes JS arithmetic for the Rust engine.
 */
(function (global) {
  const CONTRACT_ID = "babelprime.lab.v1";
  const SCHEMA_VERSION = "1.0.0";

  const NATIVE_PIPELINE = [
    "trial_division",
    "perfect_power",
    "miller_rabin",
    "pollard_rho",
    "pollard_p1",
    "ecm_stage1",
    "ecm_stage2",
  ];

  const BOUNDS = {
    seed: { min: 0, max: Number.MAX_SAFE_INTEGER },
    operation_budget: { min: 1, max: Number.MAX_SAFE_INTEGER },
    timeout_ms: { min: 0, max: Number.MAX_SAFE_INTEGER },
    ecm_b1: { min: 1, max: 50_000_000 },
    ecm_b2: { min: 0, max: 2_000_000_000 },
    ecm_max_curves: { min: 1, max: 10_000 },
  };

  function isDecimalOrHexInteger(s) {
    if (typeof s !== "string") return false;
    const t = s.trim();
    if (!t) return false;
    if (/^0x[0-9a-fA-F]+$/.test(t)) return t.length > 2;
    return /^[0-9]+$/.test(t);
  }

  function isSafeInt(n) {
    return typeof n === "number" && Number.isSafeInteger(n);
  }

  function checkBound(name, value) {
    const b = BOUNDS[name];
    if (!b) return name + " has no bound definition";
    if (!isSafeInt(value)) return name + " must be a safe integer";
    if (value < b.min || value > b.max) {
      return name + " must be in [" + b.min + ", " + b.max + "]";
    }
    return null;
  }

  function validateFactorRequest(req) {
    const errors = [];
    if (!req || typeof req !== "object") {
      return { ok: false, errors: ["request must be an object"] };
    }
    if (req.contract_id !== CONTRACT_ID) {
      errors.push("contract_id must be " + CONTRACT_ID);
    }
    if (req.schema_version !== SCHEMA_VERSION) {
      errors.push("schema_version must be " + SCHEMA_VERSION);
    }
    if (req.kind !== "factor") {
      errors.push('kind must be "factor"');
    }
    if (!isDecimalOrHexInteger(req.input || "")) {
      errors.push("input must be a non-empty decimal or 0x-hex integer string");
    }
    if (typeof req.enable_ecm !== "boolean") {
      errors.push("enable_ecm must be a boolean (native CLI --ecm)");
    }
    if (req.algorithms_interest != null) {
      if (!Array.isArray(req.algorithms_interest)) {
        errors.push("algorithms_interest must be an array when present");
      } else {
        const allowed = new Set([
          "trial",
          "rho",
          "p1",
          "ecm_stage1",
          "ecm_stage2",
          "miller_rabin",
        ]);
        for (const a of req.algorithms_interest) {
          if (!allowed.has(a)) errors.push("unknown algorithms_interest entry: " + a);
        }
      }
    }
    for (const f of Object.keys(BOUNDS)) {
      const err = checkBound(f, req[f]);
      if (err) errors.push(err);
    }
    if (
      isSafeInt(req.ecm_b2) &&
      isSafeInt(req.ecm_b1) &&
      req.ecm_b2 > 0 &&
      req.ecm_b2 <= req.ecm_b1
    ) {
      errors.push("ecm_b2 must be 0 (Stage 1 only) or > ecm_b1");
    }
    if (req.enable_ecm === false && isSafeInt(req.ecm_b2) && req.ecm_b2 > 0) {
      errors.push("ecm_b2 > 0 requires enable_ecm true");
    }
    if (req.execution_target !== "native_cli") {
      errors.push('execution_target must be "native_cli" for this static deployment');
    }
    if (req.checkpoint_path != null && typeof req.checkpoint_path !== "string") {
      errors.push("checkpoint_path must be a string or null");
    }
    if (errors.length) return { ok: false, errors: errors };
    return { ok: true, value: req };
  }

  function toCliCommand(req) {
    const parts = [
      "cargo run -p babelprime-api --release -- factor",
      JSON.stringify(req.input),
      "--seed " + req.seed,
      "--budget " + req.operation_budget,
      "--timeout-ms " + req.timeout_ms,
    ];
    if (req.enable_ecm) {
      parts.push("--ecm true");
      parts.push("--ecm-b1 " + req.ecm_b1);
      parts.push("--ecm-b2 " + req.ecm_b2);
      parts.push("--ecm-curves " + req.ecm_max_curves);
    } else {
      parts.push("--ecm false");
    }
    if (req.checkpoint_path) {
      parts.push("--checkpoint " + JSON.stringify(req.checkpoint_path));
    }
    return parts.join(" ");
  }

  function summarizeResult(result) {
    if (!result || typeof result !== "object") {
      return { ok: false, error: "result must be a JSON object" };
    }
    const factors = Array.isArray(result.factors) ? result.factors : [];
    const input =
      result.input != null ? String(result.input) : result.n != null ? String(result.n) : null;
    return {
      ok: true,
      input: input,
      completeness: result.completeness || result.status || "unknown",
      verification_status: result.verification_status || "not_checked_in_browser",
      factor_count: factors.length,
      factors: factors.slice(0, 32),
      remaining_cofactor: result.remaining_cofactor || result.cofactor || null,
      notes: result.notes || null,
    };
  }

  global.BabelPrimeContract = {
    CONTRACT_ID: CONTRACT_ID,
    SCHEMA_VERSION: SCHEMA_VERSION,
    NATIVE_PIPELINE: NATIVE_PIPELINE,
    BOUNDS: BOUNDS,
    isDecimalOrHexInteger: isDecimalOrHexInteger,
    isSafeInt: isSafeInt,
    validateFactorRequest: validateFactorRequest,
    toCliCommand: toCliCommand,
    summarizeResult: summarizeResult,
  };
})(typeof globalThis !== "undefined" ? globalThis : window);
