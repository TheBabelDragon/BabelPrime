/**
 * Versioned JSON contract for BabelPrime Lab.
 * Shared shape for the static dashboard, future native desktop UI, and remote workers.
 * Browser never substitutes JS arithmetic for the Rust engine.
 */
(function (global) {
  const CONTRACT_ID = "babelprime.lab.v1";
  const SCHEMA_VERSION = "1.0.0";

  function isDecimalOrHexInteger(s) {
    if (typeof s !== "string") return false;
    const t = s.trim();
    if (!t) return false;
    if (/^0x[0-9a-fA-F]+$/.test(t)) return t.length > 2;
    return /^[0-9]+$/.test(t);
  }

  function validateFactorRequest(req) {
    const errors = [];
    if (!req || typeof req !== "object") {
      return { ok: false, errors: ["request must be an object"] };
    }
    if (req.contract_id !== CONTRACT_ID) {
      errors.push(`contract_id must be ${CONTRACT_ID}`);
    }
    if (req.schema_version !== SCHEMA_VERSION) {
      errors.push(`schema_version must be ${SCHEMA_VERSION}`);
    }
    if (req.kind !== "factor") {
      errors.push('kind must be "factor"');
    }
    if (!isDecimalOrHexInteger(req.input || "")) {
      errors.push("input must be a non-empty decimal or 0x-hex integer string");
    }
    if (!Array.isArray(req.algorithms) || req.algorithms.length === 0) {
      errors.push("algorithms must be a non-empty array");
    } else {
      const allowed = new Set(["trial", "rho", "p1", "ecm_stage1", "ecm_stage2", "miller_rabin"]);
      for (const a of req.algorithms) {
        if (!allowed.has(a)) errors.push(`unknown algorithm: ${a}`);
      }
      if (req.algorithms.includes("ecm_stage2") && !req.algorithms.includes("ecm_stage1")) {
        errors.push("ecm_stage2 requires ecm_stage1");
      }
    }
    const numFields = ["seed", "operation_budget", "timeout_ms", "ecm_b1", "ecm_b2", "ecm_max_curves"];
    for (const f of numFields) {
      if (typeof req[f] !== "number" || !Number.isFinite(req[f]) || req[f] < 0) {
        errors.push(`${f} must be a non-negative finite number`);
      }
    }
    if (typeof req.operation_budget === "number" && req.operation_budget < 1) {
      errors.push("operation_budget must be >= 1");
    }
    if (typeof req.ecm_b1 === "number" && req.ecm_b1 < 1) {
      errors.push("ecm_b1 must be >= 1");
    }
    if (
      typeof req.ecm_b2 === "number" &&
      typeof req.ecm_b1 === "number" &&
      req.ecm_b2 > 0 &&
      req.ecm_b2 <= req.ecm_b1
    ) {
      errors.push("ecm_b2 must be 0 (Stage 1 only) or > ecm_b1");
    }
    if (req.execution_target !== "native_cli") {
      errors.push('execution_target must be "native_cli" for this static deployment');
    }
    if (req.checkpoint_path != null && typeof req.checkpoint_path !== "string") {
      errors.push("checkpoint_path must be a string or null");
    }
    if (errors.length) return { ok: false, errors };
    return { ok: true, value: req };
  }

  function toCliCommand(req) {
    const parts = [
      "cargo run -p babelprime-api --release -- factor",
      JSON.stringify(req.input),
      `--seed ${req.seed}`,
      `--budget ${req.operation_budget}`,
      `--timeout-ms ${req.timeout_ms}`,
    ];
    const ecm = req.algorithms.some((a) => a === "ecm_stage1" || a === "ecm_stage2");
    if (ecm) {
      parts.push(`--ecm-b1 ${req.ecm_b1}`);
      parts.push(`--ecm-b2 ${req.ecm_b2}`);
      parts.push(`--ecm-curves ${req.ecm_max_curves}`);
    } else {
      parts.push("--ecm false");
    }
    if (req.checkpoint_path) {
      parts.push(`--checkpoint ${JSON.stringify(req.checkpoint_path)}`);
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
      input,
      completeness: result.completeness || result.status || "unknown",
      verification_status: result.verification_status || "not_checked_in_browser",
      factor_count: factors.length,
      factors: factors.slice(0, 32),
      remaining_cofactor: result.remaining_cofactor || result.cofactor || null,
      notes: result.notes || null,
    };
  }

  global.BabelPrimeContract = {
    CONTRACT_ID,
    SCHEMA_VERSION,
    isDecimalOrHexInteger,
    validateFactorRequest,
    toCliCommand,
    summarizeResult,
  };
})(typeof globalThis !== "undefined" ? globalThis : window);
