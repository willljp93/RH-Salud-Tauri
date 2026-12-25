# Changelog

## 0.1.9 — 2026-12-25

### Corregido (CI run #9 — `npm ERESOLVE` en `vite@8.4.6` y limpieza Tailwind)
- `package.json`: actualizado `esbuild` de `"^0.25.0"` a `"^0.28.0"` para cumplir el peer opcional de `vite@8.4.6` (`^0.27.0 || ^0.28.0`) y alinear con `tsx@4.23.16` (`~0.28.0`), permitiendo `npm install` sin `--legacy-peer-deps`.
- `package.json` y `vite.config.ts`: eliminados `@tailwindcss/vite` y `tailwindcss` (no se usaban en `src/` ni en `src/index.css`, la UI usa exclusivamente Fluent UI React v9).
- Revisados los demás `peerDependencies` del frontend (`@vitejs/plugin-react@6.4.0`, `react@19.3.1`, `@types/node@22.20.8`, `@fluentui/*`, `@tanstack/*`, `react-hook-form`, `@hookform/resolvers`, `zod`, `zustand`, `echarts`): todos compatibles.

## 0.1.8 — 2026-12-25

### Corregido (CI run #8 — `tests::separator_rows_never_become_workers`)
- `crates/rh-core/src/excel.rs`: corregido `classify_separator` añadiendo normalización de diacríticos, mayúsculas, espacios/NBSP y recorte de conteos/signos al inicio y final (`"MEDICOS (42)"`, `"12\u{00a0}Médicos"`), manteniendo `Pluriempleo`, `Contrato Determinado` y `Misión` como vínculo e ignorando filas de resumen (`TOTAL`, `RESUMEN`, `SUBTOT`) antes de buscar estamentos.
- `crates/rh-core/src/tests.rs`: conservadas intactas las aserciones existentes y añadidas regresiones para conteo delante con NBSP, `Contrato Determinado` con doble espacio y fila `TOTAL MÉDICOS`.

## 0.1.7 — 2026-12-25

### Corregido (CI run #7 — `clippy::collapsible_str_replace`)
- `crates/rh-core/src/money.rs`: colapsadas las tres llamadas consecutivas `.replace('$', "").replace('\u{00a0}', "").replace(' ', "")` en `.replace(['$', '\u{00a0}', ' '], "")`.

## 0.1.6 — 2026-12-25

### Corregido (CI run #6 — incompatibilidad `calamine 0.26.1` + `zip 2.6.1`)
- Actualizado `calamine` en `Cargo.toml` (workspace, heredado por `crates/rh-core/Cargo.toml`) de `"0.26"` a `"0.30"` (licencia MIT), eliminando la dependencia de `zip 2.x` que provocaba `error[E0107]` sobre `ZipArchive<R>` al resolverse `zip 2.6.1`.
- Verificada la compatibilidad de la API usada en `crates/rh-core/src/excel.rs` y `tests.rs` (`open_workbook_auto`, `Data`, `Reader`, `sheet_names`, `worksheet_range`, `range.rows`). No se modificó ningún archivo `.rs` ya formateado.

## 0.1.5 — 2026-12-25

### Corregido (CI run #5 — 3 diffs de `cargo fmt`)
- `crates/rh-core/src/auth.rs`: envuelto `return Err(RhError::Auth("Esta cuenta se encuentra deshabilitada.".into()));` en multilínea según `rustfmt`.
- `crates/rh-core/src/models.rs`: formateadas en multilínea las variantes struct de `ExportScope` (`SingleMonth`, `Range`, `FullYear`) con un campo por línea y comas finales.
- `crates/rh-core/src/money.rs`: envuelto `return Err(RhError::Validation("Valor Excel no finito (NaN/Inf).".into()));` en multilínea según `rustfmt`.

## 0.1.4 — 2026-12-25

### Corregido (CI run #4 — 3 diffs finales de `cargo fmt`)
- `crates/rh-core/src/money.rs`: envuelto `return Err(RhError::Validation("Importe Excel fuera de rango i64.".into()));` en multilínea según `rustfmt`.
- `crates/rh-core/src/tests.rs`: reducido a un solo espacio antes de `//` en `Data::Int(100), // O: SIUM (oculta, SÍ suma)`.
- `crates/rh-core/src/tests.rs`: envueltas las dos llamadas `assert!(parsed.audit_items.iter().any(...));` (`total_mismatch` y `group_normalized`) como cadenas multilínea según `rustfmt`.

## 0.1.3 — 2026-12-25

### Corregido (CI run #3 — `cargo fmt --check`)
- Formateado completo de los archivos Rust del workspace (`src-tauri/src/lib.rs`, `crates/rh-core/src/excel.rs`, `service.rs`, `tests.rs`, `auth.rs`, `ci.rs`, `db.rs` y `money.rs`) según reglas por defecto de `rustfmt` edición 2021 (`max_width = 100`, `fn_call_width = 60`, `chain_width = 60`).
- `src-tauri/src/lib.rs`: empaquetados imports de `rh_core::service` en una línea interior (`<= 100`) y partida la asignación `let parsed =` tras el signo `=`.
- `crates/rh-core/src/excel.rs` y `service.rs`: unidas cadenas/sentencias que caben en el límite (`let cents`, `let mut k_stmt`) y extraídas variables locales para `ComparisonEstamentoRow` antes de `entry().or_insert(...)`.
- `crates/rh-core/src/tests.rs`: envueltos argumentos de `conn.execute("UPDATE months ...", ...)` por exceder `fn_call_width = 60`.
- `crates/rh-core/src/auth.rs`, `ci.rs`, `db.rs` y `money.rs`: extraídas variables locales (`msg`, `uname`, `dname`, `description`, `applied_at`, `est_id`, `est_code`, `sort_order`) en líneas límite de `params!`/`Err(format!())` sin cambiar comportamiento.
- Se mantiene `cargo fmt --all -- --check` estricto en `.github/workflows/windows-ci.yml`.

## 0.1.2 — 2026-12-25

### Corregido (CI run #2)
- Eliminado el paso `oven-sh/setup-bun` de `.github/workflows/windows-ci.yml` (el SHA `0c5077e5...` no pudo resolverse en GitHub Actions).
- Frontend y build Tauri en CI ahora usan exclusivamente `actions/setup-node@39370e3970a6d050c480ffad4ff0ed4d3fdee5af` (el SHA verificado en run #1, sin `cache: npm`), con `npm install --no-audit --no-fund`, `npm run lint`, `npm run build` y `npx --yes @tauri-apps/cli@2 build -- --locked`. Ningún paso depende ya de `bun`.
- Verificados en fuentes públicas los 4 SHAs restantes del workflow: `actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683` (`v4.2.2`), `actions/setup-node@39370e3970a6d050c480ffad4ff0ed4d3fdee5af` (`v4.1.0`), `dtolnay/rust-toolchain@e97e2d8cc328f1b50210efc529dca0028893a2d9` y `actions/upload-artifact@b4b15b8c7c6ac21ea08fcf65892d2ee8f75cf882` (`v4.4.3`).

## 0.1.1 — 2026-12-25

### Corregido (CI Windows)
- Workflow `.github/workflows/windows-ci.yml`: eliminado `cache: npm` en `actions/setup-node` (el repositorio usa `bun.lock`, no `package-lock.json`), añadido `oven-sh/setup-bun` fijado por SHA real e instalación coherente mediante `bun install --frozen-lockfile`, `bun run lint` y `bun run build` (sustituido en `0.1.2` por `npm install --no-audit --no-fund` sin `setup-bun`).
- `Cargo.lock`: añadido paso `Ensure Cargo.lock exists` en PowerShell para ejecutar `cargo generate-lockfile` solo si falta el archivo antes de `clippy`/`test`/`build`, manteniendo `--locked` después.
- Build Tauri en CI: invocado con `bunx @tauri-apps/cli@2 build -- --locked` (el CLI no figura en `package.json`; sustituido en `0.1.2` por `npx --yes @tauri-apps/cli@2 build -- --locked`).
- `crates/rh-core/src/excel.rs` y `src-tauri/src/lib.rs`: delegada la lectura `.xlsx` a `rh_core::excel::read_sheet_for_import` (eliminando uso directo de `calamine` sin declarar en `src-tauri/Cargo.toml`), reemplazada transacción `unchecked_transaction()` por `transaction()`, corregidos tipos `f64` en `set_column_width` y eliminados paréntesis redundantes (`unused_parens`) en `detect_month_from_sheet_name`.
- `crates/rh-core/src/db.rs`: reemplazadas tuplas extensas de columnas base por `struct BaseColumnSeed<'a>` para cumplir `clippy::type_complexity` bajo `-D warnings`.
- Ajustes de formato (`rustfmt`) en `crates/rh-core/src/audit.rs`, `db.rs`, `excel.rs`, `tests.rs` y `src-tauri/src/lib.rs`.
- Verificados binarios de iconos en `src-tauri/icons/`, `frontendDist: "../dist"` y rutas de artefactos NSIS/MSI/portable (`target/release/rh-salud-tauri.exe`).

## 0.1.0 — 2025-02-25

### Agregado
- Workspace Rust con `crates/rh-core` (sin UI) y `src-tauri` (Tauri 2).
- Dinero exacto en centavos `i64` con parser/formateador cubano (`4.500` = 4.500,00 CUP).
- Validador `Ci11` preservando ceros iniciales y normalizador romano de grupos (`X1`/`x`).
- Lector real `calamine` y exportador real `rust_xlsxwriter` para hojas tipo `FEBRERO`.
- Autenticación Argon2id con arranque inicial vacío y código de recuperación de un solo uso.
- Frontend React 19 + Fluent UI v9 con tema Windows 11 claro/oscuro, acento Sistema/seleccionable y opción reducir transparencias.
- `DataTable` reutilizable sobre TanStack Table + TanStack Virtual con agrupación, subtotales, filtros desplegables, redimensionado de columnas y modos de visualización de Cargo.
- Pantallas completas: Dashboard configurable con ECharts modular, Plantilla/Nómina, Comparativo mensual, Auditoría, Meses y Administración (`Datos` / `Aplicación`).
- Workflow CI `windows-latest` con acciones fijadas por SHA.
