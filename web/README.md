# BabelPrime Lab static site

Layers:

1. **UI** — `index.html`, `css/`, `js/app.js`
2. **Execution adapter** — `js/adapter.js` (validation + job staging only)
3. **Contract** — `js/contract.js` (`babelprime.lab.v1`)
4. **Computational core** — native Rust workspace (not bundled here)

Pages base path: project site `/BabelPrime/`. Asset references are relative (`./css/...`, `./js/...`).
