(function () {
  const Caps = window.BabelPrimeCapabilities;
  const Adapter = window.BabelPrimeAdapter;

  function resolveBasePath() {
    const { pathname } = window.location;
    const m = pathname.match(/^\/([^/]+)(\/|$)/);
    if (m && m[1] === "BabelPrime") {
      return "/BabelPrime/";
    }
    if (pathname.endsWith("/web/") || pathname.includes("/web/")) {
      const idx = pathname.indexOf("/web/");
      return pathname.slice(0, idx + 5);
    }
    return "./";
  }

  function initBase() {
    const base = resolveBasePath();
    const label = document.getElementById("base-path-label");
    if (label) label.textContent = "asset base: " + base;
    document.documentElement.dataset.pagesBase = base;
  }

  function initTabs() {
    const tabs = document.querySelectorAll(".tab");
    tabs.forEach((tab) => {
      tab.addEventListener("click", () => {
        const id = tab.getAttribute("data-panel");
        tabs.forEach((t) => {
          t.classList.toggle("active", t === tab);
          t.setAttribute("aria-selected", t === tab ? "true" : "false");
        });
        document.querySelectorAll(".panel").forEach((p) => {
          const on = p.id === "panel-" + id;
          p.classList.toggle("active", on);
          p.hidden = !on;
        });
      });
    });
  }

  function readForm() {
    const algorithms = Array.from(document.querySelectorAll('input[name="alg"]:checked')).map(
      (el) => el.value
    );
    const ck = document.getElementById("checkpoint_enable");
    const pathEl = document.getElementById("checkpoint_path");
    return {
      input: document.getElementById("input-n").value,
      algorithms,
      seed: document.getElementById("seed").value,
      operation_budget: document.getElementById("budget").value,
      timeout_ms: document.getElementById("timeout_ms").value,
      ecm_b1: document.getElementById("ecm_b1").value,
      ecm_b2: document.getElementById("ecm_b2").value,
      ecm_max_curves: document.getElementById("ecm_curves").value,
      checkpoint_path: ck && ck.checked ? pathEl.value : null,
    };
  }

  function setValidation(msg, isError) {
    const el = document.getElementById("validation-msg");
    el.textContent = msg;
    el.className = isError ? "result-bad" : "muted";
  }

  let lastJob = null;

  function onSubmit(ev) {
    ev.preventDefault();
    const staged = Adapter.stageFactorJob(readForm());
    const jobEl = document.getElementById("job-json");
    const copyJob = document.getElementById("btn-copy-job");
    const copyCli = document.getElementById("btn-copy-cli");
    if (!staged.ok) {
      lastJob = null;
      jobEl.textContent = "";
      copyJob.disabled = true;
      copyCli.disabled = true;
      setValidation("Validation failed: " + staged.errors.join("; "), true);
      return;
    }
    lastJob = staged;
    jobEl.textContent = staged.job_json;
    copyJob.disabled = false;
    copyCli.disabled = false;
    setValidation(staged.execution_note, false);
  }

  function renderSummary(summary, mount) {
    const factorLines = (summary.factors || [])
      .map((f) => {
        const p = f.prime != null ? f.prime : f.value;
        const e = f.exponent != null ? f.exponent : 1;
        return `<li><code>${p}</code>${e > 1 ? " ^ " + e : ""}</li>`;
      })
      .join("");
    mount.innerHTML = `
      <dl>
        <dt>input</dt><dd>${summary.input ?? "—"}</dd>
        <dt>completeness</dt><dd>${summary.completeness}</dd>
        <dt>verification</dt><dd>${summary.verification_status}</dd>
        <dt>cofactor</dt><dd>${summary.remaining_cofactor ?? "—"}</dd>
      </dl>
      <p>Factors (${summary.factor_count}):</p>
      <ul>${factorLines || "<li class='muted'>none listed</li>"}</ul>
    `;
    mount.classList.remove("muted");
  }

  function initForm() {
    const form = document.getElementById("factor-form");
    form.addEventListener("submit", onSubmit);
    const ck = document.getElementById("checkpoint_enable");
    const pathEl = document.getElementById("checkpoint_path");
    ck.addEventListener("change", () => {
      pathEl.disabled = !ck.checked;
    });
    document.getElementById("btn-copy-job").addEventListener("click", async () => {
      if (!lastJob) return;
      await navigator.clipboard.writeText(lastJob.job_json);
      setValidation("Job JSON copied.", false);
    });
    document.getElementById("btn-copy-cli").addEventListener("click", async () => {
      if (!lastJob) return;
      await navigator.clipboard.writeText(lastJob.cli);
      setValidation("CLI command copied.", false);
    });
    document.getElementById("btn-render-result").addEventListener("click", () => {
      const text = document.getElementById("result-paste").value;
      const parsed = Adapter.parseResultText(text);
      const mount = document.getElementById("result-view");
      if (!parsed.ok) {
        mount.innerHTML = `<p class="result-bad">${parsed.errors.join("; ")}</p>`;
        return;
      }
      renderSummary(parsed.summary, mount);
    });
    document.getElementById("btn-verify").addEventListener("click", () => {
      const text = document.getElementById("verify-paste").value;
      const parsed = Adapter.parseResultText(text);
      const mount = document.getElementById("verify-view");
      if (!parsed.ok) {
        mount.innerHTML = `<p class="result-bad">${parsed.errors.join("; ")}</p>`;
        return;
      }
      const check = Adapter.structuralProductCheck(parsed.raw);
      renderSummary(parsed.summary, mount);
      mount.innerHTML =
        `<p class="${check.ok ? "result-ok" : "result-bad"}">${check.message}</p>` + mount.innerHTML;
    });
  }

  document.addEventListener("DOMContentLoaded", () => {
    initBase();
    initTabs();
    Caps.renderCapabilityTable(document.getElementById("capability-table"));
    const docs = document.getElementById("docs-algorithms");
    if (docs) docs.innerHTML = Caps.algorithmDocsHtml();
    initForm();
  });
})();
