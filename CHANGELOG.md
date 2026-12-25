# Changelog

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
