---
name: kronis-ui-options-api
description: >-
  Use when building or modifying Vue 3 components, styles, themes, Tauri v2 IPC
  commands, SemiClock/TimeCards views, or Graph/MicroLabel interfaces in
  apps/kronis-desktop.
---

# Kronis Desktop & Mobile UI Conventions

## Strict Vue 3 Options API Rule
Every `.vue` file in `apps/kronis-desktop` **must** use the classic Options API:
```ts
import { defineComponent } from 'vue';

export default defineComponent({
  name: 'ExampleComponent',
  props: { ... },
  emits: [ ... ],
  data() { return { ... }; },
  computed: { ... },
  methods: { ... },
  mounted() { ... },
});
```
Never use `<script setup>`, `ref()`, `reactive()`, or Composition API helpers.

## Design System & Themes
Combine the industrial-monospace editorial design from `crdt-sql-rs` with the spatial time visualizations from `time-scheduler-client`:
- Typography: `'Azeret Mono', monospace` for UI/metrics/timestamps and `'Instrument Serif', serif` for display headers/accents.
- Theme tokens on `:root[data-theme="..."]`: `void` (default), `plasma`, `moss`, `dusk`, `paper`, `copper`, defining `--bg`, `--surface`, `--surface-2`, `--border`, `--border-2`, `--text`, `--text-2`, `--text-3`, `--accent`, `--accent-dim`, `--accent-text`, `--green`, `--red`, `--red-dim`.
- Views:
  - **Timeline (`/`):** Live `Status` timer, 24h circadian `SemiClock` (with sunrise/sunset markers and contiguous multi-day overlap clipping), `TimeCards` with right-click `Split` / `Adjust`, and 1-tap `MicroLabel` deck (`Hospital`, `Home`, `Universal` including `Wrong label`).
  - **Graph (`/graph`):** Interactive node-edge inspection & candidate inference review queue (`propose` band).
  - **History (`/history`) & Analysis (`/analysis`):** Continuous-range distribution pie chart and trend curves.
  - **Mesh (`/mesh`):** Node Ed25519 fingerprint, `user_hash`, discovered/manual peers, Space sync status.

## Tauri v2 IPC
- Commands live in `apps/kronis-desktop/src-tauri/src/` and call directly into `kronis-core` / `kronis-sync`.
- Keep all business logic and SQLite access in Rust crates; Vue components only invoke typed Tauri commands.

## Verification
1. Inside `apps/kronis-desktop`: `npm run build` (`vue-tsc --noEmit && vite build`).
2. `cargo check -p kronis-desktop` (or `cargo check --workspace` when WebKitGTK dev libraries are installed).
