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
   - Columnas del esquema y catálogos (`estamentos`, `categorias`, `grupos`, `vinculos`, `cargos`) editables y desactivables desde SQLite con verificación de uso (bloqueo `Conflict` si se intenta eliminar un elemento en uso).
   - Formulario completo de trabajadores validando todos los tipos (`text`, `long_text`, `integer`, `decimal_percent`, `date`, `boolean`, `catalog`, `money`, `ci11`, `calculated` solo lectura) y conservando campos no editados.
   - Escalas salariales con campo opcional `effectiveFrom` (`YYYY-MM`) y recálculo controlado solo sobre meses abiertos.
4. **Dashboard, comparativo, subtotales y auditoría desde Rust**:
   - Subtotales por grupo/cargo/plaza/estamento/categoría/vínculo calculados en Rust sobre **todo el mes filtrado** (no solo la página visible).
   - KPIs y series del Dashboard calculados en Rust con filtros sincronizados (`estamento`, `grupo`, `cargo`, `plaza`, `search`) usando el mismo helper que Plantilla e indicador visible de filtros activos.
   - Comparativo mensual por clave compuesta `(ci, plaza)` (`cmd_compare_months`).
   - Auditoría honesta (`AuditBatchResult`): solo marca `applied` cuando SQLite modifica filas reales; rechaza reaplicar ítems ya aplicados/ignorados y reporta motivos exactos (`not_applied`, `error`). Detecta además valores fuera de catálogo (`unknown_catalog`).
5. **Seguridad local endurecida (migración `v3`)**:
   - Tokens de sesión almacenados exclusivamente como hash SHA-256 (`sessions.token_hash`), nunca en texto plano.
   - Bloqueo temporal progresivo (`auth_rate_limits`: 5 fallos → 30 s, hasta 900 s máx., nunca permanente) en login y recuperación, auditado sin secretos.
   - Cambio obligatorio de contraseña (`must_change_password`) bloqueado tanto en UI como en todos los comandos protegidos de Rust hasta actualizar la clave (permitiendo solo cambio y cierre de sesión).
6. **Importación y exportación Excel real (`.xlsx`) ida y vuelta**:
   - Exportación de todas las columnas exportables del esquema en orden estable (`sort_order`) más `Plaza cubierta` y `En misión` (excluyendo explícitamente campos internos de BD: `id`, `month_id`, `row_order`, `updated_at` y el auxiliar `excel_total_cents`), con fórmulas `=SUM(...)` horizontales/verticales y respeto a columnas ocultas.
   - Importador dinámico por encabezados (exigiendo cobertura monetaria completa) con fallback al mapa posicional `FEBRERO` A–AA de doble encabezado sin perder `I–L`, `R–S` ni columnas ocultas `G/O/T/W/X`, además de contraste por periodo elegido, verificación SHA-256 (`expectedFileSha256`) y auditoría `unknown_catalog`.
7. **Respaldos verificados, restauración y Zona de Peligro**:
   - Respaldo mediante `VACUUM INTO`, verificación `PRAGMA integrity_check`, conteos exactos por tabla, SHA-256 y bitácora en `backups_log`.
   - Restauración verificada desde Zona de Peligro (`cmd_restore_backup`): valida existencia, SHA-256 opcional, integridad SQLite y tablas base; crea respaldo previo automático; realiza intercambio seguro con reversión ante fallos; revoca todas las sesiones y audita el evento.
   - Acciones destructivas protegidas en Rust con confirmación escrita obligatoria (`ELIMINAR MES`, `VACIAR MES`, `RESTABLECER BASE`) y bloqueo estricto de meses cerrados.
8. **Experiencia 0.4.0 (asistente Excel atómico, Áreas, Ajustes por usuario, Mica y login visual)**:
   - Asistente Excel de 5 pasos (`cmd_analyze_excel`, `cmd_import_excel_with_options`) con selección independiente de bloques (Mes, Catálogos, Escalas por moda, Esquema con inferencia de tipo), estrategia Fusionar/Reemplazar atómica por libro, `overrides` validados y vista previa antes de confirmar.
   - Migraciones `v4` y `v5`: `approved_positions` (plazas aprobadas sin doble conteo por área/cargo con vigencia anual), `users.avatar_data`, unicidad parcial de `(month_id, ci, plaza)` para admitir vacantes, unicidad mensual `idx_workers_month_card_id` (`id_tarjeta`) y blindaje de columnas base `A–Z`.
   - Sección **Ajustes** para todos los roles con preferencias visuales aisladas por usuario (perfil/avatar/clave, tema, acento real de sistema, paleta de gráficos, filas cebra, cierre automático de notificaciones y Mica/Acrylic); ajustes institucionales, instancia única en Windows y selector de inicio reservados al Administrador.
   - Login visual estilo Windows con tarjetas de usuario, avatar circular y despliegue suave únicamente de la contraseña de la aplicación (no usa Windows Hello ni clave de Windows), además de ventana maximizada con memoria de tamaño y posición.

## Pendiente documentado

- **`Cargo.lock` y verificación nativa en Windows 11**: en este entorno web no está instalado el toolchain de Rust (`cargo`, `rustc`, `rustfmt`, `clippy`) ni WebView2; `Cargo.lock`, `cargo fmt`, `cargo clippy`, `cargo test --workspace --locked` y `tauri build` deben generarse y validarse en `windows-latest` o en una estación Windows con Rust instalado.
- **Fuentes del sistema**: eliminadas las referencias externas a Google Fonts; la interfaz utiliza exclusivamente fuentes locales de Windows/sistema (`Segoe UI Variable`, `Segoe UI`, `Cascadia Mono`, `Consolas`).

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
npm run screenshots # requiere Chromium instalado: npx playwright install chromium

# Núcleo Rust y paquete Windows (en Windows / entorno con toolchain Rust)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
npx --yes @tauri-apps/cli@2 build -- --locked
```

> Capturas automáticas de UI en CI: el job `ui-screenshots` (`ubuntu-latest`) en `.github/workflows/windows-ci.yml` levanta la vista previa web (`vite preview`) con datos 100% ficticios (`mockData.ts`), captura 10 pantallas en temas `dark` y `light` (20 PNG en `artifacts/screenshots/{dark,light}/`: login manual, login estilo Windows, dashboard, plantilla agrupada con tags, nómina, importador Excel, auditoría, comparativo, administración/catálogos y ajustes) y las sube como artefacto `rh-salud-tauri-ui-screenshots` sin modificar la app ni tocar la base SQLite real.

> Nota sobre `Cargo.lock` en CI: `.github/workflows/windows-ci.yml` utiliza `actions/setup-node` con `cache: npm` (`package-lock.json` sincronizado y `bun.lock` eliminado) y ejecuta `cargo generate-lockfile` solo si `Cargo.lock` no está presente antes de correr `clippy`, `test --locked` y `tauri build -- --locked`. Se recomienda generar y versionar `Cargo.lock` desde una máquina con `cargo` disponible.

