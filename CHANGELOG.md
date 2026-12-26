# Changelog

## 0.4.0 — 2026-12-26

### Paquete completo (Pasos 1–7)
- **Importador Excel en asistente de 5 pasos (`crates/rh-core/src/excel.rs`, `ExcelImportWizardModal.tsx`)**:
  - Análisis profundo con detección de diferencias frente a SQLite (`analyze_xlsx_with_db`), selección independiente de bloques (Mes, Catálogos, Escalas, Esquema), estrategia Fusionar/Reemplazar y vista previa antes de confirmar (`import_workbook_with_options`).
- **Área vs. Cuadro, plazas vacantes, plazas aprobadas anuales e ID de tarjeta RRHH (`models.rs`, `db.rs`, `service.rs`, `PlantillaPage.tsx`, `AdminPage.tsx`, `DashboardPage.tsx`, `WorkerModal.tsx`, `ComparativoPage.tsx`, `AuditoriaPage.tsx`)**:
  - Migración `v4`: tabla `approved_positions`, columna `users.avatar_data` e índice único parcial sobre `(month_id, ci, plaza) WHERE trim(ci) <> ''` para admitir vacantes sin CI.
  - Renombrado `Estamento` → `Área` en la interfaz; `Cuadro` convertido en indicador Sí/No con agrupación virtual opcional (`estamento_con_cuadros`) y 9 indicadores configurables (`Tag` / `Col` / `Oculto`).
  - ID de tarjeta RRHH consecutivo anual (`id_tarjeta`, `cmd_resequence_card_ids`) y CRUD/resumen anual de plazas aprobadas por área y cargo.
  - Corrección de renderizado horizontal en `DataTable`, filas alternadas (cebra) y filas vacantes atenuadas.
- **Ajustes, Mica/Acrylic, acento global y memoria de ventana (`SettingsPage.tsx`, `App.tsx`, `index.css`, `fluentTheme.ts`, `DashboardPage.tsx`, `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`)**:
  - Nueva sección **Ajustes** accesible para todos los roles (perfil, avatar circular, contraseña y apariencia local); configuración institucional y reajuste anual reservados solo al Administrador.
  - Botón suelto de `Apariencia` retirado de la esquina superior derecha; movido dentro de **Ajustes**.
  - Tiempo de auto-ocultado de notificaciones configurable, filas cebra configurables, acento global aplicado vía `--accent-hex`/`--accent-rgb` (barra lateral, tablas, barras de desplazamiento, Dashboard con paleta configurable), efecto Mica/Acrylic en ventana, modales y avisos (`reduceTransparency`).
  - Ventana principal configurada para abrir maximizada y recordar tamaño/posición (`WindowStateConfig`).
- **Login visual estilo Windows y avatares circulares (`AuthGate.tsx`, `AvatarCropModal.tsx`, `AdminPage.tsx`, `SettingsPage.tsx`)**:
  - Tarjetas de cuentas de la aplicación con avatar circular y despliegue animado solo del campo de contraseña de la app (aclarando que no usa Windows Hello ni clave de Windows).
  - Controlado por `systemUiSettings` (`loginPickerEnabled`, `showAvatarsInLogin`, `institutionName`), con cambio fluido a inicio manual, recuperación de código único y primer arranque.
- **Validación y pendiente documentado**:
  - Auditoría IPC completada: 53/53 comandos invocados por `adapter.ts` coinciden en nombre y argumentos (`camelCase` ↔ `snake_case`) con `src-tauri/src/lib.rs`.
  - Este entorno Linux no dispone de toolchain Rust (`cargo`/`rustc`), por lo que `cargo fmt`, `cargo clippy`, `cargo test` y el build nativo de Windows/WebView2 quedan pendientes de ejecutar en `windows-latest` o una estación Windows.

### Correcciones de auditoría completa (`0.4.0`)
- **Motor Excel (`crates/rh-core/src/excel.rs`, `ExcelImportWizardModal.tsx`, `src/utils/xlsxWriter.ts`)**:
  - Detección automática entre modo por encabezados (con alias ampliados y exigencia de cobertura monetaria completa) y mapa posicional heredado `FEBRERO` A–AA de doble encabezado sin perder silenciosamente `I–L`, `R–S` ni columnas ocultas `G/O/T/W/X`.
  - Validación completa de `columnOverrides` para todos los campos, re-análisis obligatorio antes de confirmar cuando cambian periodo u overrides, y enlace criptográfico (`fileSha256` / `expectedFileSha256`) frente a cambios del archivo en disco.
  - Diferencias (`targetPeriodsBySheet`) y vista previa siempre contrastadas contra el mes destino elegido; Cuadros heredados sin área forzada por defecto (`Sin clasificar` coherente entre análisis e importación); importación multi-hoja atómica en transacción única con un respaldo verificado; `merge` idempotente que no duplica vacantes sin CI y conserva `id_tarjeta` y estados `applied`/`ignored` de auditoría; `rowErrors` y `backupPath` visibles en el asistente.
  - Escalas salariales calculadas por moda (evitando elegir máximos atípicos) con `scaleDiffs` visibles antes de reemplazar; inferencia automática de tipo en columnas extra (`AB+`) omitiendo `AA`.
  - Exportación `.xlsx` (Rust y vista previa web) con fórmulas `=SUM(...)` horizontales/verticales y resultados cacheados, columnas ocultas (`!visible`), diseño apaisado y estilos OOXML válidos.
- **Dominio, SQLite `v5` y seguridad IPC (`ci.rs`, `db.rs`, `service.rs`, `audit.rs`, `auth.rs`, `src-tauri/src/lib.rs`)**:
  - Normalización de grupo romano: solo `X1` normaliza a `XI`; el grupo válido `X` se conserva intacto sin falsos avisos.
  - Migración `v5`: deduplicación e índice único mensual `idx_workers_month_card_id`, además de blindaje `locked_base = 1` para todas las columnas base `A–Z`.
  - Confirmaciones escritas verificadas directamente en Rust (`ELIMINAR MES`, `VACIAR MES`, `RESTABLECER BASE`), inmutabilidad de meses cerrados en auditoría/catálogos/esquema/`save_worker`/reajuste de tarjetas, aislamiento anual de `id_tarjeta` al copiar entre años y transacciones explícitas en mutaciones de auth y catálogos.
  - `get_approved_positions_overview` sin doble conteo entre cuotas específicas y generales por área; exclusión de vacantes en métricas de Dashboard/Comparativo y ordenación real en servidor (`sortBy`/`sortDir`) más selección completa multi-página (`filteredIds`).
  - Ventana de instancia única (`tauri-plugin-single-instance`), validación de rutas en comandos de archivo, lectura de acento real del sistema sin fuentes remotas y preferencias visuales aisladas por usuario (`visualPrefsByUser`).

### Capturas automáticas de interfaz en CI (Playwright)
- **Script `scripts/capture-screenshots.mjs` (`npm run screenshots`) y job `ui-screenshots` en `.github/workflows/windows-ci.yml`**:
  - Levanta el build de vista previa web (`vite preview`) usando exclusivamente los datos 100% ficticios existentes (`mockData.ts`), sin tocar la base SQLite real ni cambiar comportamiento o seguridad.
  - Navega y guarda 20 PNG (10 pantallas × 2 temas: `dark` y `light`): login manual, login estilo Windows, dashboard, plantilla agrupada con tags, nómina, importador Excel, auditoría, comparativo, administración/catálogos y ajustes.
  - Publica `artifacts/screenshots/` como artefacto de GitHub Actions `rh-salud-tauri-ui-screenshots` (retención 14 días, fallo explícito si faltan archivos o hay errores de consola/página).
- **Corrección detectada al inspeccionar capturas (`src/components/DataTable/DataTable.tsx`)**: en vista agrupada, las filas usaban `item.id` en lugar del `row.id` de TanStack Table para consultar `rowsById`, dejando las secciones sin filas visibles; se corrigió preservando `gr.id` junto a `gr.original`.



## 0.3.0 — 2026-12-25

### Paquete de correcciones previas a prueba (sin pantallas nuevas)
- **Excel A–Z ida y vuelta (`crates/rh-core/src/excel.rs`)**:
  - Exportación en orden estable de todas las columnas exportables del esquema más `Plaza cubierta` y `En misión`, con tipos nativos Excel (`money`, `integer`, `decimal_percent`, `boolean`, `ci11` como texto `@`, fechas) y exclusión explícita documentada de campos internos (`id`, `month_id`, `row_order`, `updated_at`, `excel_total_cents`).
  - Importador dinámico por encabezados (`parse_sheet_rows_with_schema`) con fallback al mapa posicional `FEBRERO` para libros heredados y auditoría `unknown_catalog` para valores fuera de catálogo.
- **Búsqueda y subtotales de todo el mes (`service.rs`, `PlantillaPage.tsx`)**:
  - Restaurado el buscador en Plantilla (`getSearchText`), búsqueda extendida a todos los campos dinámicos `fields`, estado vacío honesto y botón de limpieza.
  - `GroupSummary` calculado en Rust sobre todo el mes filtrado antes de paginar (`list_workers_paginated`), incluyendo agrupación por `plaza`.
- **Seguridad `v3`: tokens con SHA-256, rate limit y `must_change_password` (`db.rs`, `auth.rs`, `src-tauri/src/lib.rs`, `App.tsx`, `AuthGate.tsx`)**:
  - Migración `v3`: `sessions.token` migrado a `sessions.token_hash` (SHA-256 hex) y nueva tabla `auth_rate_limits` para bloqueo temporal progresivo (5 fallos → 30 s, máx. 900 s, nunca permanente) en login y recuperación.
  - `require_password_changed` aplicado en todos los comandos protegidos de Rust (solo se permiten `cmd_validate_session`, `cmd_logout` y `cmd_change_password`) y bloqueo real en UI hasta cambiar la contraseña.
- **Formulario completo, catálogos, auditoría honesta y filtros de Dashboard (`service.rs`, `audit.rs`, `WorkerModal.tsx`, `AuditoriaPage.tsx`, `DashboardPage.tsx`, `AdminPage.tsx`)**:
  - `WorkerModal` y `validate_and_normalize_dynamic_fields` cubren y validan todos los tipos de campo del esquema preservando valores no editados.
  - Catálogos ampliados con `grupos`, edición y desactivación (`active`) y bloqueo `Conflict` al intentar eliminar elementos en uso.
  - `AuditBatchResult` reporta resultados exactos (`applied`, `ignored`, `reopened`, `not_applied`, `error`) sin marcar como aplicados ítems que no modificaron la BD.
  - Dashboard reutiliza el mismo helper de filtros en Rust (`DashboardFilter`) y muestra indicador visible de filtros activos.
- **Restauración verificada de respaldos (`db.rs`, `src-tauri/src/lib.rs`, `AdminPage.tsx`)**:
  - Nueva acción `cmd_restore_backup` en Zona Peligrosa: verifica archivo, SHA-256 opcional, `PRAGMA integrity_check` y tablas base; crea respaldo previo; intercambio seguro con reversión ante fallos; revoca sesiones activas y audita la restauración.
- **Limpieza de plantilla, fuentes y licencias (`index.html`, `src/index.css`, `package.json`, `package-lock.json`, `.env.example`, `THIRD_PARTY_LICENSES.md`)**:
  - Eliminados enlaces externos de Google Fonts, tipografías web no locales y placeholders `GEMINI_API_KEY` / `APP_URL`.
  - Renombrado `package.json` y `package-lock.json` a `rh-salud-tauri` (`0.3.0`) y añadidos `rand_core` y herramientas de compilación frontend a `THIRD_PARTY_LICENSES.md`.
- **Pendiente documentado**: generación de `Cargo.lock` y ejecución real de `cargo fmt`/`clippy`/`test --workspace --locked`/`tauri build` en `windows-latest` o estación Windows con Rust instalado.

## 0.2.0 — 2026-12-25

### Conectado end-to-end contra Rust + SQLite (sin pantallas nuevas)
- **Autenticación, sesiones y recuperación real (`crates/rh-core/src/auth.rs`, `src-tauri/src/lib.rs`, `src/components/AuthGate.tsx`, `src/App.tsx`)**:
  - Arranque inicial obligatorio sobre base vacía (`check_first_run` / `bootstrap_admin`) con generación y exhibición única del código de recuperación.
  - Inicio de sesión (`login_session`), expiración de tokens (`sessions`), cierre real de sesión (`logout_session`) y cambio de clave verificando contraseña actual e invalidando otras sesiones (`change_password`).
  - Recuperación con código de un solo uso y regeneración inmediata (`reset_password_with_recovery_code`), además de cambio forzado cuando `mustChangePassword` está activo y bitácora `auth_audit_logs` sin secretos en texto plano.
- **Pluriempleo, CRUD SQLite y migración v2 (`db.rs`, `service.rs`, `WorkerModal.tsx`, `PlantillaPage.tsx`)**:
  - Eliminada la unicidad global de `ci`; migración `v2` crea el índice único compuesto `(month_id, ci, plaza)` preservando registros previos y permitiendo al mismo `CI` ocupar múltiples plazas mientras rechaza duplicados exactos.
  - Consulta paginada y filtrado en SQLite (`list_workers_paginated`), creación/edición/eliminación transaccional verificando rol Administrador y bloqueo en meses cerrados.
- **Catálogos, escalas con vigencia, Dashboard SQL y Comparativo (`service.rs`, `DashboardPage.tsx`, `ComparativoPage.tsx`, `AuditoriaPage.tsx`, `MesesPage.tsx`, `AdminPage.tsx`)**:
  - Dashboard calculado desde SQLite en Rust (`compute_dashboard_summary`); comparativo mensual emparejado por `(ci, plaza)`; escalas salariales con `effective_from` (`YYYY-MM`) aplicadas solo a meses abiertos.
  - Gestión de usuarios (alta con clave temporal y código de recuperación mostrados una sola vez, activación/desactivación, reseteo por Admin, baja segura impidiendo eliminar al último Administrador activo).
- **Excel real, respaldos verificados y adaptación Windows 11 (`excel.rs`, `db.rs`, `adapter.ts`, `fluentTheme.ts`, `format.ts`)**:
  - Vista previa de hojas `.xlsx` reales con errores por fila (`rowErrors`), mapeo opcional de columnas (`columnOverrides`), confirmación cuando falta el año y exportación real en 4 alcances (`single_month`, `range`, `full_year`, `clean_template`) con manejo correcto al cancelar el diálogo nativo.
  - Respaldo `VACUUM INTO` con `PRAGMA integrity_check`, validación exacta de conteos por tabla respecto a la base activa, SHA-256 y bitácora `backups_log`.
  - Seguimiento en vivo de `prefers-color-scheme`, muestreo de `AccentColor` del sistema operativo y formateo numérico/fechas con `Intl`.
- **Limpieza de dependencias y CI (`package.json`, `package-lock.json`, `vite.config.ts`, `.github/workflows/windows-ci.yml`)**:
  - Eliminadas dependencias no usadas de plantilla (`@google/genai`, `express`, `lucide-react`, `dotenv`, `autoprefixer`, `tsx`, `@types/express`), eliminado `bun.lock` obsoleto y regenerado `package-lock.json` limpio.
  - Actualizado `.github/workflows/windows-ci.yml` para usar `cache: npm` y `npm ci --no-audit --no-fund`.
- **Pruebas Rust ampliadas (`crates/rh-core/src/tests.rs`)**:
  - Pruebas para auth/sesiones/recuperación de un solo uso/bitácora sin secretos/RBAC, pluriempleo `(ci, plaza)`, paginación y dashboard SQL, escalas con `effective_from`, respaldos corruptos y ciclo completo `.xlsx` exportar → previsualizar → importar + bloqueo en mes cerrado.
- **Pendiente documentado**: restauración guiada desde respaldo en la interfaz (respaldo manual sustituyendo el archivo `.sqlite` verificado); validación de ejecución de `cargo test`/`clippy`/`tauri build` en entorno Windows con toolchain Rust instalado.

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
