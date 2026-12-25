# Cómo está hecha RH Salud Tauri

## 1. Separación estricta UI vs. Dominio

La regla arquitectónica principal es que **JavaScript nunca escribe SQL ni contiene reglas de negocio definitivas**:

1. `crates/rh-core` concentra la validación de dinero en centavos (`i64`), el parser cubano (`4.500` → `450_000` centavos), la validación de `CI` de 11 dígitos, las migraciones versionadas de SQLite, la autenticación con **Argon2id**, el motor de auditoría, el comparativo mensual por `(ci, plaza)`, los cálculos SQL del Dashboard y la importación/exportación real de archivos `.xlsx`.
2. `src-tauri` actúa como adaptador liviano de Tauri 2: expone más de 40 comandos `#[tauri::command]`, gestiona el estado de la sesión activa (`AppState`), verifica tokens y permisos antes de cada acción y delega en `rh-core`.
3. Gracias a que `rh-core` no depende de ninguna librería de ventana ni UI, un cliente futuro escrito en **Slint** podrá reutilizar el mismo núcleo sin reescribir la lógica ni las pruebas.

## 2. Integridad financiera, Pluriempleo y auditoría

- Cada importe monetario se guarda en centavos enteros (`i64`). Se evita cualquier aritmética en coma flotante dentro del dominio.
- La unicidad de trabajadores en un mes es compuesta por **`(month_id, ci, plaza)`** mediante el índice único `idx_workers_month_ci_plaza` (migración `v2`): un mismo `CI` puede ocupar varias plazas distintas (por ejemplo `Plantilla` y `Pluriempleo`), mientras se rechazan duplicados exactos dentro de la misma plaza.
- Las columnas ocultas o sin encabezado del formato `FEBRERO` (por ejemplo `SIUM`, `A.S. DOC`, `G. ELEC`, `Ptes. Hosp`, `I–L`, `R`, `S`) participan igualmente del cálculo del total si `sums_to_total` está activo.
- La columna `Z` del Excel jamás se importa como valor fijo; se utiliza para auditar si el total calculado difiere del libro origen.
- Todo valor monetario inválido genera un hallazgo en `audit_items` y aparece en `rowErrors` durante la vista previa; nunca se reemplaza silenciosamente por `0`.

## 3. Seguridad, sesiones y recuperación sin correo falso

- **Arranque limpio**: si la tabla `users` está vacía, la pantalla de acceso ejecuta `check_first_run` → `bootstrap_admin` para crear el primer Administrador. No existen contraseñas ni usuarios por defecto en el código.
- **Argon2id + códigos de un solo uso**: tanto contraseñas como códigos de recuperación (`XXXXX-XXXXX-XXXXX-XXXXX`) se almacenan únicamente como hash Argon2id. Tras usar un código de recuperación se cierran las sesiones activas y se genera inmediatamente un nuevo código que se muestra una sola vez.
- **Sesiones, hash y bloqueo temporal (migración `v3`)**: cada sesión genera un token aleatorio de 32 bytes con expiración de 12 horas; SQLite almacena únicamente su hash **SHA-256** (`sessions.token_hash`). Los intentos fallidos en login y recuperación se controlan en `auth_rate_limits` con bloqueo temporal progresivo (5 fallos → 30 s, hasta 900 s máx., nunca permanente). El cambio de contraseña invalida las demás sesiones activas y borra `must_change_password` (que mientras esté activo bloquea todos los comandos protegidos en Rust y la navegación en UI). Todas las acciones sensibles quedan registradas en `auth_audit_logs` sin secretos en texto plano.

## 4. Respaldos verificados y restauración

Antes de vaciar un mes, eliminar un mes, reimportar hojas, restaurar un respaldo o restablecer la base completa, `create_verified_backup`:

1. Ejecuta `VACUUM INTO` hacia `%LOCALAPPDATA%\RH Salud Tauri\backups\`.
2. Abre la copia y ejecuta `PRAGMA integrity_check;`.
3. Comprueba que existan todas las tablas centrales y que el `COUNT(*)` de cada una coincida exactamente con la base origen.
4. Calcula el hash **SHA-256** del respaldo verificado y registra el evento en `backups_log`.

La restauración guiada (`cmd_restore_backup` en Zona Peligrosa) valida existencia, hash SHA-256 opcional, integridad SQLite y tablas base; crea un respaldo previo de seguridad; ejecuta intercambio seguro con reversión ante fallos (`std::mem::replace` + WAL checkpoint + reemplazo de archivos laterales `-wal`/`-shm`); reabre/migra la BD y revoca todas las sesiones activas.

## 5. Diseño Windows 11 con Fluent UI v9

- Construido íntegramente con **Fluent UI React v9** (`FluentProvider`, `makeStyles`/Griffel, tokens semánticos), sin Tailwind, sin shadcn y sin fuentes externas (solo tipografías locales del sistema).
- Soporta modo claro, oscuro y seguimiento en vivo del sistema operativo (`prefers-color-scheme`), además de detección de acento nativo (`AccentColor`) y paletas seleccionables.
- Incluye efecto **Mica/Acrylic** en barra lateral y cabecera con interruptor para **Reducir transparencias**.
- La tabla `DataTable` reutilizable usa `@tanstack/react-table` y virtualización real con `@tanstack/react-virtual`, conectada en Tauri a paginación, búsqueda completa y subtotales del mes en SQLite.

## 6. Estrategia de despliegue futuro

- **Local** (actual): SQLite embebido en `%LOCALAPPDATA%`.
- **Principal / Cliente**: nodo principal único con SQLite WAL y clientes autenticados por red local.
- **SQL externo (PostgreSQL)**: nueva implementación del almacenamiento detrás de los modelos de `rh-core`.
