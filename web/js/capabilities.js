/**
 * Published native-engine capability matrix (v0.4).
 * Status labels distinguish native implementation from browser availability.
 */
(function (global) {
  const CAPABILITIES = [
    {
      id: "trial",
      name: "Trial division",
      native: "implemented",
      browser: "not_executed",
      notes: "Always part of the native factor pipeline.",
    },
    {
      id: "miller_rabin",
      name: "Miller–Rabin primality",
      native: "implemented",
      browser: "not_executed",
      notes: "Seed-controlled bases; probable-prime with error bound.",
    },
    {
      id: "rho",
      name: "Pollard rho",
      native: "implemented",
      browser: "not_executed",
      notes: "Always attempted in the native pipeline when budget remains.",
    },
    {
      id: "p1",
      name: "Pollard p−1 (Stage 1)",
      native: "implemented",
      browser: "not_executed",
      notes: "Stage-1 bound; native pipeline step.",
    },
    {
      id: "ecm_stage1",
      name: "ECM Stage 1",
      native: "implemented",
      browser: "not_executed",
      notes: "Enabled via CLI --ecm; Montgomery X:Z, mid-curve resume.",
    },
    {
      id: "ecm_stage2",
      name: "ECM Stage 2",
      native: "implemented",
      browser: "not_executed",
      notes: "When --ecm and B2 > B1; prime-by-prime ladder (not BSGS).",
    },
    {
      id: "checkpoint_integrity",
      name: "Checkpoints (integrity-only)",
      native: "implemented",
      browser: "status_display_only",
      notes: "SHA-256 integrity; browser only displays paths/status text.",
    },
    {
      id: "checkpoint_auth",
      name: "Checkpoints (HMAC authenticated)",
      native: "implemented",
      browser: "status_display_only",
      notes: "HMAC-SHA-256; keys never enter this page.",
    },
    {
      id: "qs_gnfs",
      name: "Quadratic sieve / GNFS",
      native: "not_implemented",
      browser: "not_available",
      notes: "Documented future work only.",
    },
  ];

  function badgeClass(status) {
    if (status === "implemented") return "native";
    if (status === "status_display_only") return "browser";
    return "no";
  }

  function renderCapabilityTable(el) {
    if (!el) return;
    while (el.firstChild) el.removeChild(el.firstChild);
    const table = document.createElement("table");
    table.className = "cap-table";
    const thead = document.createElement("thead");
    const hr = document.createElement("tr");
    ["Component", "Native engine", "Browser page", "Notes"].forEach(function (h) {
      const th = document.createElement("th");
      th.textContent = h;
      hr.appendChild(th);
    });
    thead.appendChild(hr);
    table.appendChild(thead);
    const tbody = document.createElement("tbody");
    CAPABILITIES.forEach(function (c) {
      const tr = document.createElement("tr");
      const tdName = document.createElement("td");
      tdName.textContent = c.name;
      tr.appendChild(tdName);
      const tdN = document.createElement("td");
      const bN = document.createElement("span");
      bN.className = "badge " + badgeClass(c.native);
      bN.textContent = c.native;
      tdN.appendChild(bN);
      tr.appendChild(tdN);
      const tdB = document.createElement("td");
      const bB = document.createElement("span");
      bB.className = "badge " + badgeClass(c.browser);
      bB.textContent = c.browser;
      tdB.appendChild(bB);
      tr.appendChild(tdB);
      const tdNotes = document.createElement("td");
      tdNotes.className = "muted";
      tdNotes.textContent = c.notes;
      tr.appendChild(tdNotes);
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    el.appendChild(table);
  }

  function algorithmDocsHtml() {
    return (
      "<ul>" +
      "<li><strong>Native pipeline</strong> — trial division, perfect power, Miller–Rabin, Pollard rho, Pollard p−1, then optional ECM when <code>--ecm</code> is set.</li>" +
      "<li><strong>ECM Stage 1 / 2</strong> — gated by <code>--ecm</code>, <code>--ecm-b1</code>, <code>--ecm-b2</code>, <code>--ecm-curves</code>. Stage 2 is correctness-first (not BSGS).</li>" +
      "<li><strong>Dashboard checkboxes</strong> — interest tags only; they do not toggle individual native algorithms except ECM via the explicit Enable ECM control.</li>" +
      "<li><strong>Not implemented:</strong> quadratic sieve, GNFS, quantum order finding, ECDLP solver.</li>" +
      "</ul>" +
      '<p class="muted">See <code>docs/ALGORITHMS.md</code> in the repository for full detail.</p>'
    );
  }

  global.BabelPrimeCapabilities = {
    CAPABILITIES: CAPABILITIES,
    renderCapabilityTable: renderCapabilityTable,
    algorithmDocsHtml: algorithmDocsHtml,
  };
})(typeof globalThis !== "undefined" ? globalThis : window);
