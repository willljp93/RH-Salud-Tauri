# RH Salud Tauri

Aplicación de escritorio Windows profesional, no comercial y bajo licencia **MIT**, orientada a departamentos de Recursos Humanos del sector salud: plantilla y nómina, dashboard configurable, comparativo mensual, auditoría, gestión de meses, importación/exportación Excel real (`.xlsx`) y administración con control de roles.

## Stack cerrado (100% MIT / Apache-2.0)

- **Shell de escritorio**: Tauri 2 (`src-tauri/`)
- **Núcleo de dominio sin UI**: Rust (`crates/rh-core/`) — reutilizable por un futuro cliente Slint
  - SQLite embebido (`rusqlite` bundled) con `PRAGMA foreign_keys = ON`, modo WAL y migraciones versionadas idempotentes
  - Excel lectura real (`calamine`) y escritura real (`rust_xlsxwriter`)
  - Autenticación Argon2id, sesiones con expiración (`sessions`), códigos de recuperación de un solo uso con regeneración automática y bitácora `auth_audit_logs`
- **Interfaz**: React 19 + TypeScript + Vite
  - Fluent UI React v9 + Fluent Icons (sin Tailwind ni shadcn)
  - TanStack Table + TanStack Virtual + TanStack Query
  - ECharts modular (`echarts/core`)
  - Zustand + React Hook Form + Zod
  - Localización `Intl.NumberFormat` / `Intl.DateTimeFormat` y acento/tema reactivo al sistema operativo Windows 11

## Estructura del repositorio

```text
/src                 Frontend React 19 + Fluent UI v9
/src-tauri           Comandos IPC Tauri 2, estado de sesión y configuración de bundle Windows
/crates/rh-core      Crate Rust puro sin UI (dominio, SQLite, Excel, auth, auditoría, respaldos)
/public              Insignia oficial circular (SVG, PNG y vista previa)
/docs                Documentación en español («cómo está hecha»)
/.github/workflows   CI/CD en windows-latest con artefactos NSIS/MSI y portable
```

## Funcionalidades reales conectadas a Rust + SQLite

1. **Autenticación y RBAC real**:
   - Arranque inicial (`check_first_run` → `cmd_bootstrap_admin`) sobre base vacía sin usuarios ni claves prellenadas; muestra una sola vez el código de recuperación generado.
   - Login (`cmd_login`), validación de sesión por token con expiración (`cmd_validate_session`), cierre real de sesión (`cmd_logout`), cambio de contraseña (`cmd_change_password`, invalida otras sesiones) y recuperación de contraseña con código de un solo uso + regeneración inmediata (`cmd_recover_password`).
   - Gestión de usuarios por Administrador (`cmd_list_users`, `cmd_save_user`, `cmd_admin_reset_user_password`, `cmd_delete_user`) y registro `auth_audit_logs` sin secretos en texto plano.
2. **Plantilla, CRUD y Pluriempleo**:
   - Lectura paginada y búsqueda desde SQLite (`cmd_list_workers`), altas/ediciones/bajas transaccionales (`cmd_save_worker`, `cmd_delete_workers`) con bloqueo estricto en meses cerrados.
   - Unicidad compuesta `(month_id, ci, plaza)` con migración v2 que preserva datos existentes: permite al mismo CI ocupar distintas plazas (por ejemplo `Plantilla` + `Pluriempleo`) y rechaza duplicados exactos en la misma plaza.
3. **Catálogos, esquema dinámico y escalas con vigencia**:
   - Columnas del esquema y catálogos editables desde SQLite.
   - Escalas salariales con campo opcional `effectiveFrom` (`YYYY-MM`) y recálculo controlado solo sobre meses abiertos.
4. **Dashboard, comparativo y auditoría desde Rust**:
   - KPIs y series del Dashboard calculados en Rust (`cmd_get_dashboard_summary`).
   - Comparativo mensual por clave compuesta `(ci, plaza)` (`cmd_compare_months`).
   - Auditoría persistida en SQLite (`cmd_get_audit_items`, `cmd_update_audit_status`) aplicando o ignorando hallazgos en meses abiertos.
5. **Importación y exportación Excel real (`.xlsx`)**:
   - Selector nativo `@tauri-apps/plugin-dialog`, vista previa de hojas reales (`cmd_preview_excel`) con conteo de trabajadores, separadores, errores de fila, año faltante editable y mapeo opcional de columnas.
   - Exportación real en 4 alcances (`single_month`, `range`, `full_year`, `clean_template`) con diálogos nativos de guardado.
6. **Respaldos verificados y Zona de Peligro**:
   - Respaldo mediante `VACUUM INTO`, verificación `PRAGMA integrity_check`, comparación exacta de conteos por tabla respecto a la base activa, cálculo SHA-256 y bitácora en `backups_log`.
   - Operaciones destructivas protegidas con respaldo previo obligatorio y confirmación tipada.

## Pendiente documentado

- **Restauración guiada desde respaldo en la interfaz**: los respaldos verificados se generan, validan y listan con su ruta y SHA-256, pero aún no existe acción de restauración desde la UI (la restauración manual se realiza sustituyendo el archivo SQLite en `%LOCALAPPDATA%\RH Salud Tauri\rh_salud.sqlite` con la aplicación cerrada).
- **Verificación nativa en Windows 11**: en este entorno web no está instalado el toolchain de Rust (`cargo`, `rustc`, `rustfmt`, `clippy`) ni WebView2; las pruebas Rust y el bundle Tauri deben validarse en `windows-latest` o en una estación Windows con Rust instalado.

## Vista previa web vs. aplicación real

- **Aplicación Windows (Tauri 2)**: no utiliza `localStorage` para datos del negocio; cada operación delega mediante `invoke` en `src-tauri` y `rh-core` con errores explícitos.
- **Vista previa web (navegador)**: utiliza un almacén ficticio en `localStorage` claramente etiquetado para demostración visual, nunca con nombres ni CI reales.

## Requisitos, desarrollo y pruebas

- **Requisitos de ejecución (Windows)**: Windows 11 (x64) y Microsoft Edge WebView2 Runtime.
- **Requisitos de compilación**: Node.js 22+, npm y toolchain Rust estable (`rustfmt`, `clippy`, MSVC + Windows SDK para Tauri 2).

```bash
# Frontend
npm ci --no-audit --no-fund
npm run lint
npm run build
npm run dev

# Núcleo Rust y paquete Windows (en Windows / entorno con toolchain Rust)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
npx --yes @tauri-apps/cli@2 build -- --locked
```

> Nota sobre `Cargo.lock` en CI: `.github/workflows/windows-ci.yml` utiliza `actions/setup-node` con `cache: npm` (`package-lock.json` sincronizado y `bun.lock` eliminado) y ejecuta `cargo generate-lockfile` solo si `Cargo.lock` no está presente antes de correr `clippy`, `test --locked` y `tauri build -- --locked`. Se recomienda generar y versionar `Cargo.lock` desde una máquina con `cargo` disponible.
