(function () {
  const Caps = window.BabelPrimeCapabilities;
  const Adapter = window.BabelPrimeAdapter;

  function resolveBasePath() {
    const pathname = window.location.pathname;
    const m = pathname.match(/^\/([^/]+)(\/|$)/);
    if (m && m[1] === "BabelPrime") {
      return "/BabelPrime/";
    }
    if (pathname.endsWith("/web/") || pathname.indexOf("/web/") >= 0) {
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
    tabs.forEach(function (tab) {
      tab.addEventListener("click", function () {
        const id = tab.getAttribute("data-panel");
        tabs.forEach(function (t) {
          t.classList.toggle("active", t === tab);
          t.setAttribute("aria-selected", t === tab ? "true" : "false");
        });
        document.querySelectorAll(".panel").forEach(function (p) {
          const on = p.id === "panel-" + id;
          p.classList.toggle("active", on);
          p.hidden = !on;
        });
      });
    });
  }

  function readForm() {
    const algorithms_interest = Array.from(
      document.querySelectorAll('input[name="alg"]:checked')
    ).map(function (el) {
      return el.value;
    });
    const ck = document.getElementById("checkpoint_enable");
    const pathEl = document.getElementById("checkpoint_path");
    const enableEcmEl = document.getElementById("enable_ecm");
    return {
      input: document.getElementById("input-n").value,
      algorithms_interest: algorithms_interest,
      enable_ecm: enableEcmEl ? enableEcmEl.checked : true,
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

  function clearEl(el) {
    while (el.firstChild) el.removeChild(el.firstChild);
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = text;
    return node;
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
    clearEl(mount);
    const dl = el("dl");
    function add(dt, dd) {
      dl.appendChild(el("dt", null, dt));
      dl.appendChild(el("dd", null, dd == null ? "—" : String(dd)));
    }
    add("input", summary.input);
    add("completeness", summary.completeness);
    add("verification", summary.verification_status);
    add("cofactor", summary.remaining_cofactor);
    mount.appendChild(dl);
    mount.appendChild(el("p", null, "Factors (" + summary.factor_count + "):"));
    const ul = el("ul");
    const factors = summary.factors || [];
    if (!factors.length) {
      ul.appendChild(el("li", "muted", "none listed"));
    } else {
      factors.forEach(function (f) {
        const p = f.prime != null ? f.prime : f.value;
        const e = f.exponent != null ? f.exponent : 1;
        const li = el("li");
        const code = el("code", null, String(p));
        li.appendChild(code);
        if (e > 1) li.appendChild(document.createTextNode(" ^ " + e));
        ul.appendChild(li);
      });
    }
    mount.appendChild(ul);
    mount.classList.remove("muted");
  }

  function showMessage(mount, text, ok) {
    clearEl(mount);
    mount.appendChild(el("p", ok ? "result-ok" : "result-bad", text));
  }

  function initForm() {
    const form = document.getElementById("factor-form");
    form.addEventListener("submit", onSubmit);
    const ck = document.getElementById("checkpoint_enable");
    const pathEl = document.getElementById("checkpoint_path");
    if (ck) {
      ck.addEventListener("change", function () {
        pathEl.disabled = !ck.checked;
      });
    }
    document.getElementById("btn-copy-job").addEventListener("click", function () {
      if (!lastJob) return;
      navigator.clipboard.writeText(lastJob.job_json).then(function () {
        setValidation("Job JSON copied.", false);
      });
    });
    document.getElementById("btn-copy-cli").addEventListener("click", function () {
      if (!lastJob) return;
      navigator.clipboard.writeText(lastJob.cli).then(function () {
        setValidation("CLI command copied.", false);
      });
    });
    document.getElementById("btn-render-result").addEventListener("click", function () {
      const text = document.getElementById("result-paste").value;
      const parsed = Adapter.parseResultText(text);
      const mount = document.getElementById("result-view");
      if (!parsed.ok) {
        showMessage(mount, parsed.errors.join("; "), false);
        return;
      }
      renderSummary(parsed.summary, mount);
    });
    document.getElementById("btn-verify").addEventListener("click", function () {
      const text = document.getElementById("verify-paste").value;
      const parsed = Adapter.parseResultText(text);
      const mount = document.getElementById("verify-view");
      if (!parsed.ok) {
        showMessage(mount, parsed.errors.join("; "), false);
        return;
      }
      const check = Adapter.structuralProductCheck(parsed.raw);
      clearEl(mount);
      mount.appendChild(
        el(
          "p",
          check.ok ? "result-ok" : "result-bad",
          check.message + (check.status ? " [" + check.status + "]" : "")
        )
      );
      const summaryMount = el("div");
      renderSummary(parsed.summary, summaryMount);
      mount.appendChild(summaryMount);
    });
  }

  document.addEventListener("DOMContentLoaded", function () {
    initBase();
    initTabs();
    Caps.renderCapabilityTable(document.getElementById("capability-table"));
    const docs = document.getElementById("docs-algorithms");
    if (docs) {
      clearEl(docs);
      const html = Caps.algorithmDocsHtml();
      const parsed = new DOMParser().parseFromString(html, "text/html");
      Array.from(parsed.body.childNodes).forEach(function (n) {
        docs.appendChild(document.importNode(n, true));
      });
    }
    initForm();
  });
})();
