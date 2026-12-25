# Changelog

## 0.1.1 — 2026-12-25

### Corregido (CI Windows)
- Workflow `.github/workflows/windows-ci.yml`: eliminado `cache: npm` en `actions/setup-node` (el repositorio usa `bun.lock`, no `package-lock.json`), añadido `oven-sh/setup-bun` fijado por SHA real e instalación coherente mediante `bun install --frozen-lockfile`, `bun run lint` y `bun run build`.
- `Cargo.lock`: añadido paso `Ensure Cargo.lock exists` en PowerShell para ejecutar `cargo generate-lockfile` solo si falta el archivo antes de `clippy`/`test`/`build`, manteniendo `--locked` después.
- Build Tauri en CI: invocado con `bunx @tauri-apps/cli@2 build -- --locked` (el CLI no figura en `package.json`).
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
