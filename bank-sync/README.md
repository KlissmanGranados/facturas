# bank-sync

Microservice that downloads bank movements by driving each bank's website with
Playwright and returns them parsed. It runs apart from the Rust backend: a browser crash, a slow bank
or a leaked Chromium process never touches the main service. Banks such as
BanescOnline have no API, so a real Chromium logs in and uses the site's own
export page.

## How it works

The backend and this service talk through Redis Streams; there is no HTTP
job API. The backend publishes one encrypted job per bank account to
`bank-sync:jobs`; this service logs into the bank, downloads the statement,
**parses it into JSON movements** and publishes an encrypted result to
`bank-sync:results`. Credentials travel only inside the encrypted job and
live in memory for the length of one export.

The contract (streams, message fields, encryption, JSON shapes, idempotency
keys, error codes, parsing parity) is binding and is specified in
`odd/tasks/bank-sync-automation.md` at the repository root, items C1 to C6.
Summary:

- C1: group `bank-sync` reads `bank-sync:jobs` (created with `MKSTREAM`);
  stale pending jobs are taken over with `XAUTOCLAIM` after
  `EXPORT_TIMEOUT_MS + 125 s`; streams are trimmed to about 10000 entries.
- Dead letters: this service moves a job it could not complete after
  `MAX_DELIVERIES` deliveries to `bank-sync:jobs:dead`. The backend keeps the
  counterpart for results it cannot apply, `bank-sync:results:dead` (see
  «Sincronización bancaria automática» in the root README). This service
  neither reads nor writes that stream.
- C2: messages carry `v=1`, `runId`, `attempt`, `payload` =
  base64(nonce12 || AES-256-GCM ciphertext || tag16), AAD `job:{runId}:{attempt}`
  or `result:{runId}:{attempt}`. Unknown version, bad base64, wrong key or AAD:
  the message is acknowledged and dropped with a warning, nothing is published.
- C3: the job is `{bank, credentials, accountSuffix, from, to, lastReference?}`
  (`lastReference`: reference of the account's newest stored movement, sent
  when the account has one); the result is
  `{status:"succeeded", format, fileName, period, movements[], rawText}` or
  `{status:"failed", error:{code, message, detail?}}`. A decryptable job with an
  invalid body fails with `INVALID_INPUT`. Codes: `INVALID_INPUT`,
  `UNKNOWN_BANK`, `SESSION_BUSY`, `CAPACITY_EXCEEDED`, `LOGIN_REJECTED`,
  `SECURITY_QUESTION_UNKNOWN`, `ACCOUNT_NOT_FOUND`, `BANK_UNAVAILABLE`,
  `EXPORT_FAILED`, `TIMEOUT`, `PARSE_FAILED` (`detail` is `line N`). `detail`
  is safe to show the account owner (e.g. the security question that had no
  answer).
- C4: before working, `SET bank-sync:run:{runId}:{attempt} processing NX EX
  <timeout+120>`. A duplicate delivery never logs into the bank again: with a
  cached result it republishes it, without one it does NOT acknowledge it: the
  claim may belong to a consumer that died, so the entry stays pending and a
  later reclaim (once the claim expired) runs the job. A result is cached (`bank-sync:result:...`, 7 days), then
  published, then the job is acknowledged; if Redis is down the job stays
  pending. One bank session per user across replicas:
  `bank-sync:lock:{bank}:{sha256(username)}` (owner-checked release).
- C6: the Banesco parser (`src/infrastructure/banks/banesco/banesco-parser.ts`)
  is a port of the backend's `BanescoTxtParser` and `parse_ves_amount`; the
  same cases are tested in `banesco-parser.test.ts`. An empty file yields
  `movements: []`. BDV has no bank file: its gateway serializes the
  last-movements table as TSV (format `BDV_ONLINE`, see below) and
  `bdv-parser.ts` reads it; the backend has no parser for that format and
  only re-validates the rows.

### `GET /health`

No auth. `200 {"status":"ok","banks":["banesco","bdv","mercantil"]}` when Redis answers and the
consumer loop is alive, `503 {"status":"unavailable",...}` otherwise. It is
the only HTTP route; Docker's `HEALTHCHECK` uses it.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `REDIS_URL` | — | Required. Streams, locks and idempotency keys live here. |
| `BANK_SYNC_PAYLOAD_KEY` | — | Required. Base64 of exactly 32 bytes (`openssl rand -base64 32`); the same value as the backend's. The service refuses to start otherwise. |
| `PORT` | `8090` | `/health` only |
| `PROFILES_DIR` | `/data/profiles` | One browser profile per bank user (volume `bank-profiles`) |
| `MAX_BROWSERS` | `2` | Concurrent exports; also how many jobs are read at once |
| `STEP_TIMEOUT_MS` | `20000` | Per page step |
| `EXPORT_TIMEOUT_MS` | `150000` | Whole export, login included |
| `HEADLESS` | `true` | |
| `MAX_DELIVERIES` | `5` | A pending job delivered more often than this is moved to the dead-letter stream `bank-sync:jobs:dead` (original acknowledged, log line without payload). The backend's watchdog fails the run. |
| `SHUTDOWN_GRACE_MS` | `25000` | On SIGTERM/SIGINT: how long running exports get to unwind (browser closed, session lock released) before the process exits. The container's stop timeout (`stop_grace_period`) must exceed it. |

### Retries, deadline and shutdown

- Retry delays (Redis steps and the consumer loop's backoff) carry random
  jitter: between half and the whole exponential delay.
- `EXPORT_TIMEOUT_MS` also bounds profile preparation and browser launch. A
  browser that finishes launching after the deadline is closed and its profile
  state scrubbed.
- On SIGTERM/SIGINT the service stops reading, aborts the running exports and
  waits up to `SHUTDOWN_GRACE_MS` for them to unwind. An aborted export (shutdown,
  deadline or caller gone) closes its browser context WITHOUT logging out of the
  bank, and releases its session lock. The interrupted job publishes no result,
  its claim marker is deleted and the entry stays pending, so another replica (or
  this one after restart) reclaims and runs it. A bank logout on shutdown is not
  done (it cannot be validated without the real banks).
- The grace period of the container runtime must exceed `SHUTDOWN_GRACE_MS`
  (`docker-compose.yml` sets `stop_grace_period: 30s`), or the process is killed
  half way through the shutdown.
- Clocks, in one place (`src/application/timing.ts`): export deadline <
  session lock TTL (`EXPORT_TIMEOUT_MS + 60 s`) < claim marker TTL
  (`+ 120 s`) < reclaim idle (`+ 125 s`). The first redelivery of a job whose
  consumer died therefore finds the claim expired and runs it at once; a marker
  still alive (a slow but live consumer) leaves the entry pending.
- Mercantil: after a full batch of movements a silent wait (no response, no new
  rows) is not the end: it scrolls and waits up to two more times, then takes the
  list as complete and logs a warning. It never fails the export for that.
- Error details and logs never carry a page URL's query string or fragment.

Keep the `bank-profiles` volume: it lets the bank recognize the device and skip
the security questions. Losing it only means questions come back.

## Security notes

- Credentials live only in memory for one job. Logs carry run ids, outcomes
  and error classes, never payloads, credentials, answers or statement text;
  Redis keys never contain usernames in clear.
- Chromium would store typed form values (username, security answers) in the
  profile. `BrowserProfiles` turns autofill off before every launch and deletes
  session-restore state before and after each run; profiles keep only what
  lets the bank recognize the device (cookies, storage).
- `detail` in errors carries bank text: the shown security question, the
  bank's alert, or the masked account list for `ACCOUNT_NOT_FOUND`. Show it
  only to the account owner.
- Payloads are sealed with AES-256-GCM and bound to their run and attempt
  through the AAD, so a job cannot be replayed as another run's job. Anyone
  who can write to `bank-sync:jobs` without the key is ignored. No port is
  published; `/health` is the only route and carries no data.
- Cancelling an export (deadline, client gone, shutdown) closes the browser
  without logging out of the bank; that bank session stays open until it
  expires, so an immediate retry may get `LOGIN_REJECTED`.

## Architecture (hexagonal)

```
src/
  domain/            ExportRequest (+ job parsing), SyncError codes, movements, security-question matching
  application/
    ports.ts         BankGateway, StatementParser, KeyedLock, SlotPool, PayloadCipher
    export-movements.ts   use case: gateway, one session per bank user, bounded browsers, parse
    process-job.ts   use case: one job message end to end, with the C4 idempotency
  infrastructure/
    banks/banesco/   BanescoGateway (Playwright), BanescoTxtParser, pure format helpers
    banks/bdv/       BdvGateway (Playwright), BdvOnlineParser, pure format helpers
    banks/mercantil/ MercantilGateway (Playwright), MercantilOnlineParser, pure format helpers
    banks/shared/    parseVesAmount (port of the backend's parse_ves_amount)
    browser/         persistent profile per bank user (hashed, no usernames on disk)
    crypto/          AES-256-GCM payload cipher
    locking/         in-memory lock (tests, CLI) and Redis lock (shared by replicas)
    queue/           Redis stream consumer (driving), run store and result publisher (driven)
    http/            driving adapter: GET /health
    cli/             driving adapter: manual runs
  composition.ts     wires adapters; the only file that lists the banks and parsers
  main.ts            service entry point
```

### Adding a bank

1. Create `src/infrastructure/banks/<bank>/<bank>-gateway.ts` implementing
   `BankGateway` (`bank` is the job's `bank` value, e.g. `mercantil`). Throw
   `SyncError` with the existing codes; reuse `findAnswer` for questions and
   `BrowserProfiles` for the browser profile.
2. Return a `format` code for which a `StatementParser` exists, or add one
   (`<bank>-parser.ts`) that mirrors the backend's parser for that format.
3. Add the gateway and the parser to the lists in `src/composition.ts`.

Locking, idempotency and error mapping then work unchanged.

### Banesco login map

All inside the iframe `#ctl00_cp_frmAplicacion`:

1. `LoginDNA.aspx`: `#txtUsuario`.
2. `AU_ValDNA.aspx`, only for an unrecognized device: two random questions
   (`#txtPrimeraR`, `#txtSegundaR`).
3. `ContrasenaDNA.aspx`: `#txtClave`, plus the frequent-use box `CBMachine`,
   which the service ticks so later runs skip step 2.
4. When the bank refuses, the frame lands on `CAU/Comunes/Error.aspx` with the
   reason as text (for example "Su Clave de Acceso está vencida."). After the
   password was sent it fails with `LOGIN_REJECTED` and is never retried
   (lockout risk); before that, with `BANK_UNAVAILABLE`. `detail` carries the
   bank's text.

Export: `MovimientosCuenta.aspx` (range query) → `Exportar.aspx` with the
predefined format → `.txt`, decoded like the backend does (UTF-8 without BOM,
Latin-1 fallback) and parsed. Up to 3000 movements per export.

### BDV map (job `bank: "bdv"`)

BDVenlínea (`https://bdvenlinea.banvenez.com`) is an Angular Material SPA
whose API payloads are encrypted in the browser, so the gateway reads the DOM.

1. `input[formcontrolname=username]` + "Entrar", then the dialog "Introduce
   tu contraseña": `input[formcontrolname=password]` + "Continuar" →
   `/main/posicionconsolidada`. No security questions were asked from a new
   device; an unmapped step fails with `BANK_UNAVAILABLE` and the page's
   control names. Username and password are each submitted once: a rejected
   password fails with `LOGIN_REJECTED` and is never retried (lockout risk). The password dialog sometimes stays open over the home page;
   the gateway reloads it.
2. In `table.table-saldo-cuenta` the row whose masked account (`0102***8348`)
   ends with `accountSuffix`; its `subject` icon opens "Consulta de
   movimientos" (`app-modal-movimientos-cuentas`). The bank often answers its
   query (`queryLastMovements`) with HTTP 200 and no movements: the dialog
   closes with an error or stays without a table. The gateway opens it again in
   the same session, up to three more times (after 5, 10 and 15 s), and then
   fails with `BANK_UNAVAILABLE`.
3. Cells are read by header position (Fecha, Referencia, Descripción,
   Débito / Crédito, Monto, Saldo). If the job's `lastReference` is on the
   first page (10 rows), reading stops there. Otherwise the page size goes to
   50 and pages are read until the page holding it, or to the end; a full
   read must match the paginator total. Whole pages are kept, since a
   reference can repeat (a payment and its fee).

The bank only offers the **last movements** (no date range), so `from`/`to`
do not narrow the query: the rows read are sent and the backend's
fingerprints (date, reference, amount, balance) drop what an earlier sync
stored. Movements older than what the bank lists cannot be synced this way;
a monthly PDF upload (`BDV_PDF`) covers those.

`rawText` is TSV: the header `Fecha, Referencia, Descripción, Débito / Crédito,
Monto, Saldo`, then one line per row as displayed (newest first). The parser
returns rows oldest first and fails with `PARSE_FAILED` on a row whose sign
contradicts DEBITO/CREDITO. Some movements (interest credits) have no
reference; they are kept with an empty one, and the backend never sends an
empty `lastReference`.

**Third-party script.** As of 2026-11-27 the site's `index.html` loads
`/assets/bdv81mjs-red.js`, an obfuscated loader that injects a script from an
unrelated `netlify.app` host, a pattern typical of credential skimmers. The
gateway blocks every request outside `*.banvenez.com` / `*.banvenez.com.ve`,
that asset explicitly, and service workers (whose requests routes cannot see).

### Mercantil map (job `bank: "mercantil"`)

Mercantil en Línea Personas (`https://www30.mercantilbanco.com`) is an Angular
Material SPA whose API responses on `apimbu.mercantilbanco.com` are encrypted
client-side, so the gateway reads the DOM.

1. `/login`: `input#username` + `input#password` + "Iniciar"
   (`button.button-wrapper__btn-primary`), submitted at most once.
2. `/secure-access` (unrecognized connection/device only): two random security
   questions (`#question-1`, `#question-2` → `input[name="ng.form1.responses.0/1"]`,
   matched via `findAnswer` — supports `{question:"*", answer}` or `securityAnswer`
   for users with a single answer across all questions) and `"Equipo de uso personal"`
   (`label.radio-image[for="personal"]`) → `/summary`.
3. `/summary`: finds the `div.summary-section-card` ending with `accountSuffix`,
   clicks the account label on the card, which navigates directly to
   `/account/account-detail`.
4. `/account/account-detail`: selects each month in `melp-movement-select mat-select`
   overlapping `[from, to]` (newest first) and scrolls `table[aria-label="operation table"]`
   in 30-row batches until `"No posees más movimientos por cargar"`, `lastReference`
   is reached, or dates pass `from`. A month whose table never hydrates fails with
   `BANK_UNAVAILABLE`, and a month still loading full batches after 50 scrolls fails
   with `EXPORT_FAILED` instead of returning partial rows. Synthetic `Saldo Inicial` / `Saldo Final`
   rows (`000000000000000`) are omitted; direction comes from
   `img.container-icon-currency[alt="deposit" | "withdrawal"]` (`CREDITO` / `DEBITO`).
   `rawText` is TSV (`MERCANTIL_ONLINE`) and `MercantilOnlineParser` returns
   movements oldest first with `balanceCents: null`.
5. Logout clicks `div.li:has(img[alt="Cerrar sesión"])` → `/login`. Requests
   outside `*.mercantilbanco.com` and service workers are blocked.

## Development

```bash
pnpm install
pnpm test          # unit tests, no browser, no Redis
pnpm typecheck
```

Redis integration tests (lock, idempotency keys, stream round trip, reclaim)
run only when `REDIS_TEST_URL` is set; use a throwaway container:

```bash
docker run -d --rm --name bank-sync-test-redis -p 127.0.0.1:56399:6379 redis:7.4-alpine
REDIS_TEST_URL=redis://127.0.0.1:56399 pnpm test
docker stop bank-sync-test-redis
```

Run the service (needs a Redis):

```bash
REDIS_URL=redis://127.0.0.1:6379 BANK_SYNC_PAYLOAD_KEY=$(openssl rand -base64 32) \
  PROFILES_DIR=/tmp/bank-profiles pnpm start
```

Manual run against the real bank, without Redis (prompts without echoing
secrets, prints the parsed `succeeded` / `failed` JSON into the file):

```bash
scripts/try-banesco.sh 4508 2026-11-01 2026-11-27 /path/outside/repo/out.json
scripts/try-bdv.sh 8348 /path/outside/repo/out.json [last-reference]
scripts/try-mercantil.sh 3245 2026-06-01 2026-06-30 /path/outside/repo/out.json [last-reference]
```
