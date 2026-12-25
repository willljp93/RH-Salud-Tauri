# RH Salud Tauri

Aplicación de escritorio Windows profesional, no comercial y bajo licencia **MIT**, orientada a departamentos de Recursos Humanos del sector salud: plantilla y nómina, dashboard configurable, comparativo mensual, auditoría, gestión de meses, importación/exportación Excel real (`.xlsx`) y administración con control de roles.

## Stack cerrado (100% MIT / Apache-2.0)

- **Shell de escritorio**: Tauri 2 (`src-tauri/`)
- **Núcleo de dominio sin UI**: Rust (`crates/rh-core/`) — reutilizable por un futuro cliente Slint
  - SQLite embebido (`rusqlite` bundled)
  - Excel lectura real (`calamine`) y escritura real (`rust_xlsxwriter`)
  - Autenticación segura (`argon2` Argon2id + códigos de recuperación de un solo uso)
- **Interfaz**: React 19 + TypeScript + Vite
  - Fluent UI React v9 + Fluent Icons (sin Tailwind ni shadcn)
  - TanStack Table + TanStack Virtual + TanStack Query
  - ECharts modular (`echarts/core`)
  - Zustand + React Hook Form + Zod

## Estructura del repositorio

```text
/src                 Frontend React 19 + Fluent UI v9
/src-tauri           Comandos IPC Tauri 2 y configuración de bundle Windows
/crates/rh-core      Crate Rust puro sin UI (dominio, SQLite, Excel, auth, auditoría)
/public              Insignia oficial circular (SVG, PNG y vista previa)
/docs                Documentación en español («cómo está hecha»)
/.github/workflows   CI/CD en windows-latest con artefactos NSIS/MSI y portable
```

## Reglas de datos clave

- Base SQLite almacenada en `%LOCALAPPDATA%\RH Salud Tauri\rh_salud.sqlite` (no migra desde `%APPDATA%`).
- Primer arranque crea el usuario Administrador sobre base **vacía** (sin datos demo ni claves prellenadas).
- Dinero almacenado estrictamente en centavos enteros `i64` (formato cubano: `4.500` = cuatro mil quinientos CUP).
- Carnet de Identidad (`CI`) almacenado como texto de 11 dígitos preservando ceros a la izquierda.
- Importación Excel detecta separadores de estamento y subsecciones (`Pluriempleo`, `Contrato Determinado`, `Misión`) sin crear trabajadores ficticios.
- Columnas ocultas o sin encabezado que marcan `sums_to_total` suman al total calculado y se auditan contra la columna `Z`.
- Respaldo verificado (`VACUUM INTO` + `PRAGMA integrity_check` + SHA-256) obligatorio antes de operaciones destructivas.

## Vista previa web vs. aplicación real

- **Vista previa web (AI Studio)**: utiliza `src/api/adapter.ts` con un almacén ficticio en `localStorage` claramente etiquetado. Nunca contiene nombres ni CI reales.
- **Aplicación Windows (Tauri 2)**: cada operación delega mediante `invoke` en `src-tauri`, que valida sesión y permisos en Rust (`rh-core`).

## Modos futuros documentados (no implementados en v0.1.0)

1. **Local** (actual): un equipo con SQLite local en `%LOCALAPPDATA%`.
2. **Principal / Cliente (solo SQLite)**: estación principal sirviendo operaciones serializadas sobre LAN con respaldo centralizado.
3. **SQL externo (PostgreSQL primero)**: adaptador de repositorio alternativo en `rh-core` manteniendo intacta la capa de dominio.

## Desarrollo y pruebas

```bash
# Frontend / vista previa web
npm install --no-audit --no-fund
npm run dev

# Núcleo Rust (en entorno con toolchain Rust instalado)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

> Nota de lockfiles en CI (`.github/workflows/windows-ci.yml`): el workflow usa `actions/setup-node` sin `cache: npm` (`npm install --no-audit --no-fund`, `npm run lint`, `npm run build` y `npx --yes @tauri-apps/cli@2 build -- --locked`) para no depender de `package-lock.json` ni de `bun`. Si `Cargo.lock` aún no está versionado, ejecuta `cargo generate-lockfile` antes de `clippy`/`test`/`build` y conserva `--locked` a continuación; se recomienda generar y hacer commit de `Cargo.lock` en una máquina con Rust instalado para fijar versiones de forma reproducible.
