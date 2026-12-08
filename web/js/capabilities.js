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
      notes: "Native job pipeline; bounded by trial limit / budget.",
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
      notes: "Budget and timeout aware.",
    },
    {
      id: "p1",
      name: "Pollard p−1 (Stage 1)",
      native: "implemented",
      browser: "not_executed",
      notes: "Stage-1 bound; native only.",
    },
    {
      id: "ecm_stage1",
      name: "ECM Stage 1",
      native: "implemented",
      browser: "not_executed",
      notes: "Montgomery X:Z, Suyama curves, mid-curve resume.",
    },
    {
      id: "ecm_stage2",
      name: "ECM Stage 2",
      native: "implemented",
      browser: "not_executed",
      notes: "Prime-by-prime Montgomery ladder with B2; correctness-first (not BSGS).",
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
    const rows = CAPABILITIES.map(
      (c) => `<tr>
        <td>${c.name}</td>
        <td><span class="badge ${badgeClass(c.native)}">${c.native}</span></td>
        <td><span class="badge ${badgeClass(c.browser)}">${c.browser}</span></td>
        <td class="muted">${c.notes}</td>
      </tr>`
    ).join("");
    el.innerHTML = `<table class="cap-table">
      <thead><tr><th>Component</th><th>Native engine</th><th>Browser page</th><th>Notes</th></tr></thead>
      <tbody>${rows}</tbody>
    </table>`;
  }

  function algorithmDocsHtml() {
    return `
      <ul>
        <li><strong>Trial division</strong> — native; finds small factors up to a bound.</li>
        <li><strong>Miller–Rabin</strong> — native probable-prime test; not a proof for large n.</li>
        <li><strong>Pollard rho / p−1</strong> — native, budget/timeout limited.</li>
        <li><strong>ECM Stage 1</strong> — native Montgomery ladder with mid-curve checkpoint/resume.</li>
        <li><strong>ECM Stage 2</strong> — native prime-by-prime Stage 2 with B1/B2; slower correctness-first design (not Brent–Suyama BSGS).</li>
        <li><strong>Not implemented:</strong> quadratic sieve, GNFS, quantum order finding, ECDLP solver.</li>
      </ul>
      <p class="muted">See <code>docs/ALGORITHMS.md</code> in the repository for full detail.</p>
    `;
  }

  global.BabelPrimeCapabilities = {
    CAPABILITIES,
    renderCapabilityTable,
    algorithmDocsHtml,
  };
})(typeof globalThis !== "undefined" ? globalThis : window);
