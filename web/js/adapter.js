/**
 * Execution adapter: browser-side validation and job staging only.
 * Does not call WASM, does not implement factoring in JavaScript.
 */
(function (global) {
  const C = function () {
    return global.BabelPrimeContract;
  };

  function buildRequestFromForm(form) {
    const interest = Array.isArray(form.algorithms_interest) ? form.algorithms_interest : [];
    const enableEcm =
      typeof form.enable_ecm === "boolean"
        ? form.enable_ecm
        : interest.indexOf("ecm_stage1") >= 0 || interest.indexOf("ecm_stage2") >= 0;
    return {
      contract_id: C().CONTRACT_ID,
      schema_version: C().SCHEMA_VERSION,
      kind: "factor",
      input: String(form.input || "").trim(),
      enable_ecm: enableEcm,
      algorithms_interest: interest,
      seed: Number(form.seed),
      operation_budget: Number(form.operation_budget),
      timeout_ms: Number(form.timeout_ms),
      ecm_b1: Number(form.ecm_b1),
      ecm_b2: Number(form.ecm_b2),
      ecm_max_curves: Number(form.ecm_max_curves),
      checkpoint_path: form.checkpoint_path ? String(form.checkpoint_path) : null,
      execution_target: "native_cli",
      native_pipeline: C().NATIVE_PIPELINE.slice(),
    };
  }

  function stageFactorJob(form) {
    const req = buildRequestFromForm(form);
    const v = C().validateFactorRequest(req);
    if (!v.ok) {
      return { ok: false, errors: v.errors };
    }
    return {
      ok: true,
      request: v.value,
      job_json: JSON.stringify(v.value, null, 2),
      cli: C().toCliCommand(v.value),
      execution_note:
        "Job staged for native_cli only. The browser did not factor this integer. " +
        "Native CLI runs a fixed pipeline (trial → MR → rho → p−1 → optional ECM); " +
        "individual algorithm checkboxes are interest tags only.",
    };
  }

  function parseResultText(text) {
    try {
      const obj = JSON.parse(text);
      const summary = C().summarizeResult(obj);
      return summary.ok
        ? { ok: true, raw: obj, summary: summary }
        : { ok: false, errors: [summary.error] };
    } catch (e) {
      return { ok: false, errors: ["invalid JSON: " + (e && e.message ? e.message : String(e))] };
    }
  }

  function structuralProductCheck(result) {
    try {
      const input =
        result.input != null ? String(result.input) : result.n != null ? String(result.n) : null;
      if (!input || !/^[0-9]+$/.test(input)) {
        return {
          ok: false,
          status: "unverified",
          message:
            "Browser structural check requires decimal input field; use native verifier otherwise.",
        };
      }
      const factors = Array.isArray(result.factors) ? result.factors : [];
      if (!factors.length) {
        return {
          ok: false,
          status: "unverified",
          message:
            "No factors listed — structural check unverified (not treated as success).",
        };
      }
      let prod = 1n;
      for (const f of factors) {
        const p = f.prime != null ? String(f.prime) : f.value != null ? String(f.value) : null;
        const e = f.exponent != null ? Number(f.exponent) : 1;
        if (!p || !/^[0-9]+$/.test(p)) {
          return {
            ok: false,
            status: "failed",
            message: "Factor entry missing decimal prime.",
          };
        }
        if (!Number.isSafeInteger(e) || e < 1) {
          return {
            ok: false,
            status: "failed",
            message: "Factor exponent must be a safe integer >= 1.",
          };
        }
        let pe = 1n;
        const pb = BigInt(p);
        for (let i = 0; i < e; i++) pe *= pb;
        prod *= pe;
      }
      const cofactor = result.remaining_cofactor || result.cofactor;
      if (cofactor != null && String(cofactor) !== "" && String(cofactor) !== "1") {
        const c = String(cofactor);
        if (!/^[0-9]+$/.test(c)) {
          return {
            ok: false,
            status: "failed",
            message: "Cofactor is not a decimal integer string.",
          };
        }
        prod *= BigInt(c);
      }
      const matches = prod === BigInt(input);
      return {
        ok: matches,
        status: matches ? "structural_match" : "failed",
        message: matches
          ? "Structural product matches input (browser BigInt check only — not babelprime-verify)."
          : "Structural product does not match input.",
        product: prod.toString(),
      };
    } catch (e) {
      return {
        ok: false,
        status: "failed",
        message: "Structural check failed: " + (e && e.message ? e.message : String(e)),
      };
    }
  }

  global.BabelPrimeAdapter = {
    buildRequestFromForm: buildRequestFromForm,
    stageFactorJob: stageFactorJob,
    parseResultText: parseResultText,
    structuralProductCheck: structuralProductCheck,
  };
})(typeof globalThis !== "undefined" ? globalThis : window);
