# Facturador multiusuario

Sistema de facturación multiusuario con backend en Rust (PostgreSQL) y un cliente web que consume su API REST.

## Componentes

| Carpeta | Tecnología | Descripción |
| --- | --- | --- |
| [`backend/`](backend/) | Rust · axum · sqlx · PostgreSQL | API REST, arquitectura hexagonal |
| [`web-svelte/`](web-svelte/) | SvelteKit 3 · Svelte 5 · TypeScript · Vite | Cliente web SPA |
| [`docs/api/`](docs/api/) | Bruno | Colección de todos los endpoints del API |
| [`docs/comments/`](docs/comments/) | Markdown | Documentación técnica detallada |

El contrato del API está en [`docs/comments/api-contract.md`](docs/comments/api-contract.md).

## Documentación técnica

El código fuente no lleva comentarios. Toda la documentación de diseño, arquitectura y decisiones está en `docs/comments/`:

| Documento | Contenido |
| --- | --- |
| [Backend](docs/comments/backend.md) | Arquitectura hexagonal, autorización, modelo de datos, reglas de negocio, i18n |
| [Web](docs/comments/web.md) | Cliente web vanilla JS — estructura, puertos, rutas, decisiones, pruebas |
| [Infraestructura](docs/comments/infrastructure.md) | Docker, volúmenes, redes, puertos |
| [Backups](docs/backups.md) | Respaldos programados del servidor: configuración, rotación, formato y restauración por línea de comandos (en inglés) |

## Cobrar y Pagar

Las facturas tienen dos sentidos y cada uno tiene su propio menú, historial, balances y exportaciones:

- **Cobrar:** facturas emitidas por la cuenta (dinero que entra). Es el flujo de siempre.
- **Pagar:** facturas recibidas de proveedores (dinero que sale). El número es el del proveedor y se escribe a mano.

El inicio muestra el resumen de cada sentido y el balance neto (Cobrar − Pagar).

## Bolsillos

Un bolsillo registra un ahorro a lo largo del tiempo. Se encuentra en el menú **Bolsillos**.

- Se pueden **agregar** o **retirar** fondos. El saldo es lo agregado menos lo retirado y nunca queda negativo: un retiro mayor que el saldo se rechaza, y también editar o eliminar un movimiento si los fondos ya se retiraron.
- Cada movimiento puede llevar una **comisión** (por ejemplo, la de la red o la del banco). El importe es lo que se envía, con la comisión incluida: al agregar fondos el saldo suma solo lo que llega, y al retirar descuenta todo el importe. Se puede escribir la comisión o lo que llegó. El movimiento bancario puede coincidir con lo enviado o con lo recibido.
- Cada bolsillo tiene una sola moneda, que no se puede cambiar cuando ya tiene movimientos. Un bolsillo con movimientos no se puede eliminar.
- Cada movimiento puede llevar, de forma opcional, **soportes** (archivos) y un **movimiento bancario** que lo respalde, sea crédito o débito. Si el monto o la moneda no coinciden, se pide confirmación.
- Un movimiento bancario tiene un solo destino: una nota o un bolsillo. Al desvincularlo o eliminar el movimiento del bolsillo, vuelve a quedar sin conciliar.
- Las cuentas compartidas en modo lectura pueden consultar los bolsillos y descargar los soportes, pero no modificarlos.

La API está documentada en `docs/api/pockets/`.

## Facturas recurrentes y envío automático

- Cada cliente puede tener **plantillas recurrentes** (items, impuestos, retenciones, moneda y notas) con un calendario: semanal, quincenal o mensual (día del mes), hora, zona horaria, fecha de inicio y fecha de fin opcional. Se pueden pausar y reanudar.
- Un proceso en segundo plano (revisa cada minuto) genera la factura cuando llega la hora: sale **Pendiente**, con el siguiente número emitido y la tasa BCV del momento. Si el servidor estuvo apagado, se genera **una** factura por el período más reciente, no una por cada período perdido. Si no hay una tasa reciente (menos de 24 h), no se crea la factura y el error queda en el historial de la plantilla.
- Cada período se ejecuta una sola vez (clave única plantilla + período), aunque haya varios procesos o reinicios.
- "Generar ahora" crea una factura extra a mano sin cambiar el calendario.
- Cada cuenta puede configurar **varios remitentes de correo** (Gmail, Outlook personal con Microsoft, Microsoft 365, SMTP propio) en `/accounts/{id}/mail-senders`: uno es el predeterminado (el primero que se crea; al borrarlo pasa al más antiguo). Una plantilla puede elegir su remitente y el envío manual puede elegir otro. Orden al enviar: remitente elegido > remitente de la plantilla > predeterminado > SMTP del servidor.
- Con **envío automático** activado en la plantilla (desactivado por defecto), la factura generada se envía en PDF al correo de facturación del cliente usando el remitente de la plantilla (o el remitente predeterminado de la cuenta). Si el envío falla, la factura se conserva y el fallo queda en el historial. Sin envío automático, cada factura puede enviarse manualmente una sola vez.

## Sincronización bancaria automática

- El backend publica un trabajo cifrado por cuenta en el stream `bank-sync:jobs`; el servicio `bank-sync/` responde en `bank-sync:results`. Las cuentas Binance no pasan por la cola: el backend las lee con la API de Binance en una tarea propia (hasta 4 a la vez; las demás esperan al siguiente ciclo de 30 s), así una lectura lenta no detiene a las otras cuentas.
- Un resultado que no se puede procesar no se reintenta para siempre: si está mal formado (versión desconocida, campos inválidos, no descifra) se aparta de inmediato; si falla al aplicarse (base de datos caída, error, más de 30 s) se reintenta como máximo 10 veces, con al menos 60 s entre entregas. Después se copia al stream de letra muerta **`bank-sync:results:dead`** (el equivalente de `bank-sync:jobs:dead` del servicio, con `originalId`, `deliveries` y `reason`; el payload sigue cifrado) y se confirma el original. En el log aparece el id de la ejecución y el motivo, nunca el payload.
- Solo cuando un resultado agotó sus entregas, la ejecución a la que pertenecía se marca como intento fallido sin respuesta del servicio (`WORKER_UNRESPONSIVE`) y sigue la política de reintentos habitual; si no se puede registrar, la recupera el vigilante tras `BANK_SYNC_RUN_TIMEOUT_MINUTES` (10 por defecto). Un resultado mal formado se aparta sin tocar su ejecución, porque nada de un mensaje que no se puede autenticar debe cambiar una ejecución: también la recupera el vigilante. Lo mismo ocurre con una lectura de Binance interrumpida por un apagado: queda en curso y el vigilante la falla pasado ese tiempo.
- Para revisar el stream: `XRANGE bank-sync:results:dead - +`.

## Usuarios y permisos

- Un usuario **admin** administra el sistema (crea usuarios, respaldos, sincronización bancaria, UVT) y no tiene datos de negocio; un usuario normal puede recibir permisos de administración. El primer admin se crea en el primer arranque (ver abajo).
- Cada usuario tiene su propia cuenta con clientes, impuestos, facturas, adjuntos y configuración.
- El propietario de una cuenta puede otorgar **acceso de lectura** a otro usuario (por ejemplo, a su contador) y retirarlo en cualquier momento.
- Un lector ve los datos de la cuenta compartida pero no puede crear, editar ni eliminar nada.

## Idiomas

Español e inglés. Los textos de las interfaces y los mensajes del API están centralizados en archivos de traducción:

- **Backend:** `backend/locales/{es,en}.json`
- **Web:** `web-svelte/src/lib/i18n/locales/{es,en}.json`

El API responde en el idioma indicado en la cabecera `Accept-Language`.

---

## Levantar con Docker

`docker-compose.yml` define tres servicios:

| Servicio | Puerto | Descripción |
| --- | --- | --- |
| `db` | `127.0.0.1:55432` | PostgreSQL 17 con volumen `pgdata` |
| `backend` | `8080` | API REST; espera a `db` y aplica migraciones al arrancar |
| `web` | `8081` | Compila `web-svelte/` con `pnpm build` y sirve el estático con nginx; reenvía `/api/` al backend |

### 1. Crear `.env`

Copia estas variables en un archivo `.env` en la raíz del proyecto:

```dotenv
POSTGRES_USER=facturas
POSTGRES_PASSWORD=una-clave-para-la-base
POSTGRES_DB=facturas
JWT_SECRET=un-secreto-aleatorio-de-al-menos-32-bytes
JWT_TTL_MINUTES=60
SESSION_MAX_DAYS=30
REFRESH_COOKIE_SECURE=true
TRUST_PROXY_HEADERS=true
CORS_ALLOWED_ORIGINS=http://localhost:8081
MAX_UPLOAD_BYTES=10485760
DEFAULT_LOCALE=es
# Opcionales: 2FA y correo
# MFA_ENCRYPTION_KEY=<salida de: openssl rand -base64 32>
# WEBAUTHN_RP_ID=facturas.example.com
# WEBAUTHN_RP_ORIGIN=https://facturas.example.com
# SMTP_HOST=smtp.example.com   (obsoleto: solo siembra la configuración la primera vez)
# SMTP_FROM=Facturador <no-reply@example.com>
```

Variables de sesión (todas opcionales):

| Variable | Defecto | Descripción |
| --- | --- | --- |
| `JWT_TTL_MINUTES` | `60` | Vida del JWT de acceso. |
| `SESSION_MAX_DAYS` | `30` | Vida máxima de una sesión; el refresh token no puede extenderla. |
| `REFRESH_COOKIE_SECURE` | `true` | Marca la cookie `facturador_refresh` como `Secure`. Pon `false` solo en desarrollo con `http://localhost`. |
| `TRUST_PROXY_HEADERS` | `false` | Usa el último valor de `X-Forwarded-For` como IP del cliente en el límite de intentos. Actívalo solo detrás de un proxy que lo sobrescriba o añada (el nginx de `web` lo hace); con `false` se usa la IP de la conexión. |

Límites de tiempo (todas opcionales; enteros positivos en segundos, un valor inválido impide arrancar):

| Variable | Defecto | Descripción |
| --- | --- | --- |
| `REQUEST_TIMEOUT_SECONDS` | `30` | Tiempo máximo de una petición ordinaria (máximo `3600`). Al vencer, la petición se cancela y responde `503 request.timeout` (con el mismo formato y mensaje localizado que el resto de errores) y se registra la ruta y el límite, nunca el contenido. Las rutas que pueden tardar más tienen un límite propio, fijo y mayor (nunca menor que este valor): envío de factura por correo y generación de una factura recurrente (360 s), prueba de envío SMTP (180 s), subida de adjuntos y de estados de cuenta (600 s), PDF de factura, conexión con Microsoft y verificación de claves de Binance (60 s), envío de códigos por correo (60 s) y sugerencia de tasa (`EXCHANGE_RATE_TIMEOUT_SECONDS` + 15 s). El límite cubre hasta que el servidor produce la respuesta: una descarga que ya empezó a transmitirse no se corta. |
| `DB_STATEMENT_TIMEOUT_SECONDS` | `20` | Tiempo máximo de cada sentencia SQL de las peticiones y de los procesos en segundo plano (máximo `3600`); es menor que el de la petición, así que una sentencia atascada falla (y se revierte) antes de que la petición se corte, y responde como error interno. Se aplica a cada conexión del pool y no a la base ni a `DATABASE_URL`: las migraciones del arranque (corren en una conexión propia, sin este límite), `pg_dump` y la sesión del ciclo de tasas no lo heredan. |
| `SMTP_TIMEOUT_SECONDS` | `20` | Tiempo máximo para conectar con el servidor de correo (máximo `120`), en toda sesión SMTP saliente: remitentes de cada cuenta, correo del sistema y buzones de Microsoft. Solo limita el intento de conexión: no limita lo que tarde el servidor en responder una vez conectado. Cada envío tiene su propio límite, que es el que corta a un servidor que acepta la conexión y calla: el envío de factura, 300 s; un aviso en segundo plano, 60 s; los correos con código y las pruebas de envío, el límite de petición de su ruta. |

Los avisos por correo que notifican un cambio ajeno (activar o desactivar una cuenta, restablecer la contraseña, conceder o retirar permisos de administración, activar o desactivar la verificación en dos pasos) se envían en segundo plano: la petición responde sin esperar al servidor de correo, hay como máximo 32 en vuelo por servicio; si están todos ocupados, el aviso espera un hueco hasta 10 s en una cola de como máximo 64 avisos, y solo si la cola está llena o la espera se agota se descarta, con un aviso en el log (así un fallo largo del correo no acumula tareas sin límite); cada aviso con hueco se abandona a los 60 s y un fallo solo se registra (con el id de usuario y el tipo de aviso, nunca con la dirección ni un código). Al apagar el proceso los avisos pendientes se pierden. Los correos con el código que la persona escribe a continuación (verificar el correo, recuperar o desactivar la verificación en dos pasos) siguen enviándose dentro de la petición y su fallo se sigue devolviendo como `503 email.send_failed`.

Verificación en dos pasos y correo (todas opcionales; el backend arranca sin ellas):

| Variable | Defecto | Descripción |
| --- | --- | --- |
| `MFA_ENCRYPTION_KEY` | sin definir | Clave AES-256-GCM en base64 (32 bytes) con la que se cifran los secretos TOTP en la base de datos. Genérala con `openssl rand -base64 32`. Sin ella, los endpoints de 2FA responden `503 mfa.unavailable` y el login no cambia. Un valor que no sea base64 de 32 bytes impide arrancar. No la pierdas ni la cambies: los secretos ya guardados dejarían de descifrarse. |
| `SMTP_HOST` | sin definir | **Obsoleto (`SMTP_*`, salvo `SMTP_ALLOW_PRIVATE_HOSTS`):** el correo saliente del sistema se configura en Administración (`GET`/`PUT /admin/mail/settings`) y vive en la base de datos, con la contraseña cifrada con `MFA_ENCRYPTION_KEY`. Si al arrancar la tabla `system_mail_settings` está vacía y `SMTP_HOST` está definido, `SMTP_*` se copia una sola vez (necesita `MFA_ENCRYPTION_KEY`; sin ella se registra un error y no se siembra); después se ignoran (aviso en el log en cada arranque). Servidor SMTP. Sin configuración, registrar/verificar el correo, activar 2FA y la recuperación por correo responden `503 mfa.email_unavailable`. |
| `SMTP_PORT` | `587` (`starttls`), `465` (`tls`), `25` (`none`) | Puerto SMTP. |
| `SMTP_USERNAME`, `SMTP_PASSWORD` | sin definir | Credenciales SMTP (opcionales; nunca se registran en logs). |
| `SMTP_FROM` | obligatoria si hay `SMTP_HOST` | Remitente, p. ej. `Facturador <no-reply@example.com>`. |
| `SMTP_TLS` | `starttls` | `starttls`, `tls` (TLS implícito) o `none`. Al guardar un remitente o la configuración de Administración, usuario y contraseña con `none` se rechazan (`422 smtp.credentials_require_tls`); lo ya guardado así sigue enviando hasta que se vuelva a guardar. |
| `SMTP_ALLOW_PRIVATE_HOSTS` | `false` | Sigue siendo variable de entorno. Afecta a los remitentes (SMTP) de cada cuenta y al correo del sistema configurado en Administración (al guardar y al probar). Por defecto se rechaza (`422 smtp.host_not_allowed`) un servidor que sea o resuelva a una dirección de loopback, privada (RFC 1918, `100.64.0.0/10`, `fc00::/7`), link-local, no especificada o multicast, al guardar y antes de cada conexión (el DNS puede cambiar). Actívalo (`true`) solo si el SMTP de las cuentas es interno, p. ej. un relay en tu red. |
| `MS_OAUTH_CLIENT_ID` | sin definir | Id (público, sin secreto ni URL de redirección) de una app de Microsoft Entra registrada para cuentas personales, con el permiso delegado `SMTP.Send` de Office 365 Exchange Online (`https://outlook.office.com/SMTP.Send`) y "Allow public client flows" activado. Habilita **Outlook personal (Outlook.com / Hotmail)** en Configuración: Microsoft desactivó la autenticación básica (incluidas las contraseñas de aplicación) en el SMTP de las cuentas personales (`535 5.7.139 ... basic authentication is disabled`), así que esas cuentas se conectan con OAuth2 por código de dispositivo: el usuario abre `https://microsoft.com/devicelogin`, escribe el código que muestra la aplicación y acepta. Sin esta variable `microsoft_available` es `false` y `POST /accounts/{id}/mail-senders/{sid}/microsoft/connect` responde `503 smtp.microsoft_unavailable`; Gmail, Outlook empresarial (Microsoft 365, que conserva la contraseña) y los SMTP propios no cambian. Requiere `MFA_ENCRYPTION_KEY`: los tokens de acceso y refresco y el código de dispositivo se guardan cifrados con ella (AES-256-GCM), nunca se devuelven por la API ni se registran en logs. Si Microsoft revoca el permiso, la cuenta queda en `oauth_status: reconnect_required`, el envío falla con `422 smtp.microsoft_reconnect_required` (la factura se conserva) y hay que volver a conectar. |
| `MS_OAUTH_AUTHORITY` | `https://login.microsoftonline.com/consumers/oauth2/v2.0` | Base de los endpoints `/devicecode` y `/token` de Microsoft. Solo se cambia para apuntar a un servidor de pruebas. |
| `WEBAUTHN_RP_ID` | `localhost` | Relying party id de las llaves de acceso (passkeys, WebAuthn): el dominio (sin esquema ni puerto) al que quedan ligadas. Debe ser el dominio desde el que se sirve la web o un sufijo registrable suyo; cambiarlo invalida las llaves ya registradas. En producción pon el dominio real, p. ej. `facturas.example.com`. |
| `WEBAUTHN_RP_ORIGIN` | `http://localhost:8081` | Origen exacto (esquema + host + puerto) de la web que registra y usa las llaves de acceso; debe ser `http`/`https` y coincidir con el rp id. Si no coincide, el navegador rechaza la ceremonia (`422 passkey.registration_failed`) y el backend no arranca con una combinación inválida. Las llaves de acceso exigen HTTPS salvo en `localhost`. |

Tasas de cambio sugeridas (todas opcionales). `GET /api/v1/exchange-rates/suggestion?from=USD&to=VES` devuelve una tasa **sugerida y referencial** (unidades de `to` por 1 `from`): el BCV (https://www.bcv.org.ve/) para pares con VES y Frankfurter (datos del BCE) para el resto. Cada consulta de la fuente se guarda como una fila del historial (`exchange_rates`); una tarea en segundo plano la renueva cada `RATE_REFRESH_SECONDS` y, al arrancar con la tabla vacía, se hace una carga inicial (máx. 15 s, nunca impide el arranque). La sugerencia es la fila más reciente del par, con `age_seconds` y `stale` (más de 30 min). Si un par no tiene filas se consulta la fuente en vivo; si falla, no hay sugerencia y la tasa se ingresa a mano. Con varias réplicas solo una ejecuta cada ciclo (bloqueo consultivo de Postgres). El bloqueo vive en una conexión propia del ciclo (fuera del pool) que se cierra al terminar, aunque el ciclo falle o se cancele, de modo que nunca queda retenido.

Todas las tareas en segundo plano (facturas recurrentes, exportaciones, copias de seguridad, sincronización bancaria, tasas y limpieza) ejecutan cada ciclo aislado: si un ciclo falla con un pánico se registra como error y el siguiente ciclo corre tras su intervalo normal.

Limpieza de filas muertas: cada hora (la primera ejecución llega una hora después del arranque, nunca al arrancar) una tarea elimina, por lotes de 1000 filas, las sesiones (`auth_sessions`) revocadas o cuya vida absoluta (`expires_at`) terminó hace más de 30 días (una sesión que aún puede renovarse nunca se borra) y los desafíos WebAuthn vencidos hace más de 1 día. Solo registra cuántas filas eliminó; es segura con varias réplicas a la vez.

| Variable | Defecto | Descripción |
| --- | --- | --- |
| `BCV_RATES_URL` | `https://www.bcv.org.ve/` | Página del BCV de la que se leen las tasas (USD, EUR, CNY, RUB, TRY). |
| `FRANKFURTER_URL` | `https://api.frankfurter.dev/v1` | URL base de la API Frankfurter. |
| `BINANCE_P2P_URL` | `https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search` | Búsqueda pública (no documentada) de anuncios de Binance P2P; la tasa USDT/VES es la mediana de la primera página. |
| `BINANCE_API_URL` | `https://api.binance.com` | URL base de la API REST de Binance, usada para sincronizar una cuenta Binance (clave API de solo lectura) y conciliar sus movimientos USDT. |
| `EXCHANGE_RATE_TIMEOUT_SECONDS` | `8` | Tiempo máximo de cada consulta a una fuente. Debe ser un entero positivo. |
| `RATE_PAIRS` | `USD/VES,EUR/VES,USD/EUR,USDT/VES` | Pares (`DESDE/HASTA`, separados por coma) que la tarea en segundo plano mantiene al día. |
| `RATE_REFRESH_SECONDS` | `600` | Segundos entre dos actualizaciones del historial. Debe ser un entero positivo. |

Estados de cuenta bancarios. Cada cuenta bancaria (`/api/v1/accounts/{account_id}/bank-accounts`) recibe estados de cuenta por `POST .../bank-accounts/{id}/statements` (multipart, campo `file`; `?dry_run=true` solo muestra la vista previa y no escribe nada). Formatos: TXT de Banesco y PDF de Banco de Venezuela; cada formato es una estrategia (`StatementParser`) registrada en `ParserRegistry`, así que añadir otro banco o un estándar (camt.053, MT940, OFX) solo requiere una implementación y su registro. Antes de guardar, cada archivo se valida (la cadena de saldos y, en BDV, los totales declarados); si falla se guarda un intento `FAILED` sin movimientos. Los movimientos son idempotentes (huella de fecha, referencia, monto y saldo), por lo que importar archivos que se solapan no duplica nada. Los PDF se leen con `pdftotext` (paquete `poppler-utils`, ya incluido en la imagen Docker del backend).

Conciliación. Un movimiento bancario se vincula a una factura existente (recibo de pago) con `POST /api/v1/accounts/{account_id}/invoices/{id}/bank-links` (`{ movement_id, confirm_amount_mismatch?, mark_paid? }`); `GET` la lista con lo aplicado y lo pendiente y `DELETE .../bank-links/{movement_id}` la deshace. Un crédito paga una factura emitida y un débito una recibida; cada movimiento se usa una sola vez (marcado `MATCHED`, `409 reconciliation.movement_already_linked` si se repite, incluso en concurrencia) y una factura admite varios movimientos (pagos parciales). El monto acumulado se compara con el monto a pagar de la factura (total menos retenciones) en la moneda de la cuenta bancaria con una tolerancia del mayor entre 1,00 y 0,5 %; fuera de ella hace falta `confirm_amount_mismatch`. Una factura con vínculos no se puede anular, y al eliminar la factura sus movimientos quedan libres.

Listado paginado y resumen. `GET /api/v1/accounts/{account_id}/invoices` sigue devolviendo todas las facturas de la cuenta (sin cambios). `GET .../invoices/page` acepta los mismos filtros y `direction`, más `page` (desde 1), `page_size` (25 por defecto, máximo 100) y `sort` (`date_desc` por defecto, `date_asc`, `number_asc|desc`, `client_asc|desc`, `total_asc|desc`; los empates salen de más nuevo a más antiguo, fecha y luego id descendentes, en ambos sentidos) y responde `{ invoices, page, page_size, count, totals, ids, ids_limit, ids_truncated }`: solo las facturas de la página, con la forma de siempre, y el conteo, los totales y los ids (hasta 500) de todo el conjunto filtrado. `GET .../invoices/summary?display_currency=&today=` calcula en el servidor las cifras del tablero (por dirección: mes, total, pendiente, serie de seis meses y las seis últimas notas) con el `today` que envía el cliente. Ambos exigen el mismo acceso que el listado, y cada importe usa la versión de redondeo de su factura. Los impuestos y las retenciones traen `invoice_count`, el número de facturas que los usan.

| Variable | Defecto | Descripción |
| --- | --- | --- |
| `PDFTOTEXT_PATH` | `pdftotext` | Binario de poppler que extrae el texto de los PDF de estados de cuenta. |

La verificación TLS siempre está activa. El BCV sirve una cadena de certificados incompleta, así que el backend confía además en el intermedio de Sectigo que firma su certificado (`backend/certs/`, válido hasta 2036-03-21); si el BCV cambia de emisor y las consultas fallan, hay que reemplazar ese archivo.

Los correos (código de verificación, código de recuperación y avisos de 2FA activada/desactivada/inicio de sesión con recuperación) se envían en texto plano en el idioma de la cuenta (`es`/`en`).

Con `docker compose`, el tráfico llega al backend a través de nginx, por eso el ejemplo de `.env` activa `TRUST_PROXY_HEADERS`. Sin él, todos los clientes compartirían la IP del proxy en el límite de intentos de login (5 fallos por IP y usuario cada 15 min). El inicio de sesión con llave de acceso tiene sus propios límites por IP: 5 intentos fallidos cada 15 min y, aparte, 300 inicios de ceremonia cada 15 min (cada uno guarda un desafío); un inicio de sesión exitoso reinicia ambos contadores.

Las variables `POSTGRES_*` son opcionales (por defecto `facturas`/`facturas`/`facturas`). El compose las usa para armar `DATABASE_URL` del backend, por lo que un `DATABASE_URL` en `.env` se ignora dentro de Docker. Las variables `ADMIN_USERNAME`, `ADMIN_PASSWORD` y `ADMIN_DISPLAY_NAME` ya no existen (se ignoran con una advertencia en el log). Si no existe ningún admin, el backend imprime en su log (nivel WARN) un token de un solo uso; abre `/setup` en el cliente web y úsalo para crear el primer admin.

### 2. Arrancar

```bash
docker compose up -d --build
```

### 3. Acceder

Abre `http://localhost:8081`; si es el primer arranque, completa `/setup` con el token del log del backend (`docker compose logs backend | grep "First-run setup"`) y luego inicia sesión.

Para empezar con la base vacía: `docker compose down -v` (borra volúmenes incluidos los adjuntos) y vuelve a levantar.

---

## Desarrollo sin Docker

Levanta solo la base de datos con Docker y ejecuta cada componente por separado:

```bash
# Base de datos
docker compose up -d db

# Backend
cd backend
DATABASE_URL=postgres://facturas:facturas@localhost:55432/facturas \
JWT_SECRET=un-secreto-aleatorio-de-al-menos-32-bytes \
cargo run

# Cliente web (en otra terminal)
cd web-svelte
pnpm install
pnpm dev
```

### Cliente web — comandos

Desde `web-svelte/` (requiere Node 24 y pnpm):

| Comando | Descripción |
| --- | --- |
| `pnpm dev` | Vite dev server en `http://localhost:8081` con HMR; reenvía `/api` a `localhost:8080` |
| `pnpm build` | Compila estático a `build/` con `200.html` para SPA fallback |
| `pnpm preview` | Sirve `build/` en `localhost:8081` con reenvío de `/api` |
| `pnpm test` | Ejecuta pruebas con Vitest |
| `pnpm check` | Verifica tipos con svelte-check + TypeScript |

Para apuntar a otro backend en desarrollo: `FACTURAS_API_URL=http://host:puerto pnpm dev`. Para compilar contra un servidor fijo: `VITE_API_URL=https://api.ejemplo.com pnpm build`.

### Cliente web — notas

- Por defecto llama al API en el mismo origen (`/api/v1`). Si se compila contra otro servidor, el backend debe incluir ese origen en `CORS_ALLOWED_ORIGINS`.
- La sesión se guarda en `sessionStorage`: sobrevive a recargar pero se pierde al cerrar la pestaña.
- PDF, ZIP de exportaciones y CSV usan la descarga del navegador; los adjuntos se abren en una pestaña nueva.

---

## Datos del sistema anterior

La carpeta `data/` contiene la base SQLite de la versión monousuario. No se migra automáticamente a PostgreSQL.

## Licencia

MIT
