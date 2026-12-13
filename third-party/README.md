# Third-party source provenance

## Firefox Translations (fxtranslate)

The vendored `static/wasm/fxtranslate_wasm_bg.wasm` is the exact published WebAssembly binary in [fxtranslate 0.5.0](https://www.npmjs.com/package/fxtranslate/v/0.5.0), under the Mozilla Public License 2.0. Its source is [gregtatum/translations at f2f77cd302bf616367aaf836c034af23dff6266f](https://github.com/gregtatum/translations/tree/f2f77cd302bf616367aaf836c034af23dff6266f/inference-rs). Build recipe: `inference-rs/npm/scripts/build-wasm.sh`, using `wasm-pack build --target nodejs` for `inference-rs/crates/fxtranslate-wasm` and the upstream workspace lockfile. This records the upstream artifact identity, not a claim of a reproduced build.

- npm archive: https://registry.npmjs.org/fxtranslate/-/fxtranslate-0.5.0.tgz
- Registry SHA-512 integrity: `sha512-WMgXujsA+J39XyamOEExNGvBWRSriwYLEDotvrlDFeBiU6sPQC+23QXk2GX7i5sh2K9jNtSYYRRI6ZcKzUuSrA==`
- WASM: 368547 bytes; SHA-256 `46f36fa4450b94a0cd96d1f4501ac162a55b2e7ed58df9735fc90822d77323a0`; Git blob `0edb19b545e3e7b09cbebddfdb0615fcbe78b5d0`.
- Original upstream JS glue SHA-256: `630909b4384dae4b14c119fb3872e664e022d135124448f3a66ed53300d897a9`. Local `src/lib/fxtranslateWasm.js` adapts CommonJS exports and Node filesystem loading to ES modules and asynchronous browser WASM initialization; the modified source is provided here under MPL-2.0.
- License: [MPL-2.0](fxtranslate/LICENSE).

## Material Symbols

The documentation feature icons in `static/features_icons` derive from [Google Material Symbols Outlined, revision 10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7](https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/symbols/web). The eight 24px SVG sources are `symbols/web/<name>/materialsymbolsoutlined/<name>_24px.svg`: cloud_download, code, delete, extension, info, link_2, palette, search. The only local adaptation is the light/dark fill color. Copyright Google LLC; [Apache-2.0](material-symbols/LICENSE).

Font license files are retained under `src/assets/fonts`. See [LEGAL.md](../LEGAL.md) for the application logo attribution and project licensing.
