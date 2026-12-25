# Cómo está hecha RH Salud Tauri

## 1. Separación estricta UI vs. Dominio

La regla arquitectónica principal es que **JavaScript nunca escribe SQL ni contiene reglas de negocio definitivas**:

1. `crates/rh-core` concentra la validación de dinero en centavos (`i64`), el parser cubano (`4.500` → `450_000` centavos), la validación de `CI` de 11 dígitos, las migraciones seguras de SQLite, la autenticación con **Argon2id**, el motor de auditoría, el comparativo mensual y la importación/exportación real de archivos `.xlsx`.
2. `src-tauri` actúa como adaptador liviano de Tauri 2: expone comandos `#[tauri::command]`, gestiona la sesión y el diálogo nativo Abrir/Guardar, y delega cada operación en `rh-core`.
3. Gracias a que `rh-core` no depende de ninguna librería de ventana ni UI, un cliente futuro escrito en **Slint** podrá reutilizar el mismo núcleo sin reescribir la lógica ni las pruebas.

## 2. Integridad financiera y auditoría

- Cada importe monetario se guarda en centavos enteros (`i64`). Se evita cualquier aritmética en coma flotante dentro del dominio.
- Las columnas ocultas o sin encabezado del formato `FEBRERO` (por ejemplo `SIUM`, `A.S. DOC`, `G. ELEC`, `Ptes. Hosp`, `I–L`, `R`, `S`) participan igualmente del cálculo del total si `sums_to_total` está activo.
- La columna `Z` del Excel jamás se importa como valor fijo; se utiliza para auditar si el total calculado difiere del libro origen.
- Todo valor monetario inválido genera un hallazgo en `audit_items`; nunca se reemplaza silenciosamente por `0`.

## 3. Respaldos verificados

Antes de vaciar un mes, eliminar un mes, reimportar o restablecer la base completa, `create_verified_backup`:

1. Ejecuta `VACUUM INTO` hacia `%LOCALAPPDATA%\RH Salud Tauri\backups\`.
2. Abre la copia y ejecuta `PRAGMA integrity_check;`.
3. Calcula el hash **SHA-256** del respaldo verificado.

## 4. Diseño Windows 11 con Fluent UI v9

- Construido íntegramente con **Fluent UI React v9** (`FluentProvider`, `makeStyles`/Griffel, tokens semánticos), sin Tailwind ni shadcn.
- Soporta modo claro, oscuro y seguimiento del sistema operativo, además de acento «Sistema» y paletas seleccionables.
- Incluye efecto **Mica/Acrylic** en barra lateral y cabecera con interruptor para **Reducir transparencias**.
- La tabla `DataTable` reutilizable usa `@tanstack/react-table` y virtualización real con `@tanstack/react-virtual`.

## 5. Estrategia de despliegue futuro

- **Local** (v0.1.0): SQLite embebido en `%LOCALAPPDATA%`.
- **Principal / Cliente**: nodo principal único con SQLite WAL y clientes autenticados por red local.
- **SQL externo (PostgreSQL)**: nueva implementación del almacenamiento detrás de los modelos de `rh-core`.
