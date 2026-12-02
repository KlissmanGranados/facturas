# Backend (Rust + PostgreSQL)

The `backend/` crate (`facturas-backend`) is the multi-user API defined in [`api-contract.md`](api-contract.md). It ports the single-user desktop rules to per-account data, adds users, an admin, and read-only sharing between accounts. Source files carry no comments (rule S8); this document is where the explanations live.

## Quick path

1. Start PostgreSQL and export the required variables (see [Configuration](#configuration)):
   `DATABASE_URL=postgres://... JWT_SECRET=<32+ bytes>`
2. Run `cargo run` inside `backend/`. Migrations run on startup. When no active admin exists the backend logs a one-time setup token and `POST /setup/admin` (token, username, display name, password) creates the first pure admin; `GET /setup/status` tells whether setup is still needed.
3. Check `GET http://localhost:8080/api/v1/health` returns `{ "status": "ok" }`, then log in with the Bruno collection in `docs/api/` (environment `local`).

Run the tests:

```bash
cd backend
cargo test                                    # domain + application tests, HTTP tests skip
TEST_DATABASE_URL=postgres://facturas:facturas@localhost:55432/facturas_backend_test cargo test
```

Build the image: `docker build -t facturas-backend backend/` (listens on 8080, runs as uid 10001, attachments in the `/data/attachments` volume, export archives in `/data/exports`).

## Architecture

Hexagonal: dependencies only point inwards.

| Layer | Path | Contains | May depend on |
| --- | --- | --- | --- |
| Domain | `src/domain/` | Entities, value objects, validation (`prepare` functions), totals, numbering, error codes | `chrono`, `strum`, `thiserror` only |
| Application | `src/application/` | Ports (`ports.rs`) and use-case services; all authorization decisions | Domain |
| Infrastructure | `src/infrastructure/` | Adapters: `postgres/`, `security/`, `storage/`, `http/`, `config.rs`, `i18n.rs`, `wiring.rs` | Application, domain, frameworks |
| Composition root | `src/main.rs` | Reads config, connects, migrates, issues the first-run setup token when no admin exists, serves | Everything |

Key files:

| Concern | File |
| --- | --- |
| Error codes and their HTTP category | `src/domain/error.rs` |
| Invoice rules (`prepare`, totals, filter, next number) | `src/domain/invoice.rs` |
| Ports (repository, storage, hasher, token, upload source traits) | `src/application/ports.rs` |
| Owner/reader checks | `src/application/access.rs` |
| Service wiring for PostgreSQL | `src/infrastructure/wiring.rs` |
| Routes (path constants) | `src/infrastructure/http/routes.rs`, `router.rs` |
| SQL schema | `src/infrastructure/postgres/migrations/0001_initial_schema.sql` |
| Message catalogs | `backend/locales/es.json`, `backend/locales/en.json` |

### Request lifecycle

1. `CorsLayer` → `TraceLayer` → `localize_errors` middleware → route.
2. Extractors run in handler-argument order: `CurrentUser` (bearer token → user loaded from the database), `ApiPath`, `ApiQuery`, `ApiJson` / `ApiMultipart`. Each maps framework rejections to an error code (`request.invalid_path`, `request.invalid_query`, `request.malformed_json`, `request.invalid_multipart`).
3. The handler converts the DTO into a domain input and calls one service method with the actor and the `account_id` from the path.
4. The service checks access first, then existence (404), then validation (422), then uniqueness (409).
5. Errors travel as `Failure { code, params, detail }`. `ApiError` turns it into the status code and stores the `Failure` in the response extensions; `localize_errors` resolves the language from `Accept-Language` and writes `{ "error": { "code", "message" } }`. A bare 413 produced by a body-limit layer becomes `request.body_too_large`.
6. `detail` is only logged (for 500 responses) and never sent to clients.

## Authorization

Every user owns exactly one account whose id is the user id.

| Caller vs account | GET routes | POST / PUT / DELETE routes |
| --- | --- | --- |
| Owner (`actor.id == account_id`) | allowed | allowed |
| Reader (row in `account_grants`) | allowed | `403 access.read_only` |
| Anyone else, including admins | `403 access.denied` | `403 access.denied` |

- `AccessService::permission` reads `account_grants` on every request, so a revoke takes effect on the reader's next request.
- A non-existent account answers `403 access.denied`, so account ids cannot be probed.
- Every repository method receives `owner_id` and every SQL statement filters by it. Ids from the path (client, tax, invoice, attachment) are always resolved inside the addressed account, so a foreign id answers 404.
- Admin-only routes (`/users`, `/users/{id}/status|password|admin`) go through the `AdminUser` extractor (pure admin or `admin_granted`, never deactivated); admins have no special access to other accounts (assumption A4).
- `/me/grants` always acts on the caller's own account.

## Data model

All tables live in one migration. Every business table has `owner_id BIGINT REFERENCES users`.

| Table | Notes |
| --- | --- |
| `users` | `username` unique, `role IN ('admin','user')`, Argon2id hash in `password_hash` |
| `account_grants` | `(owner_id, reader_id)` unique, owner and reader must differ |
| `settings` | One row per owner (`owner_id` primary key); absent row means defaults |
| `clients` | `(owner_id, document_type, document_number)` unique |
| `taxes` | Unique index on `(owner_id, lower(name))`; rate checked 0..100 |
| `invoices` | `direction IN ('issued','received')` (default `issued`); partial unique indexes: issued `(owner_id, invoice_number)`, received `(owner_id, client_id, invoice_number)`; `(client_id, owner_id)` references `clients (id, owner_id)` with `ON DELETE RESTRICT` |
| `invoice_items`, `invoice_taxes`, `invoice_attachments` | `(invoice_id, owner_id)` references `invoices (id, owner_id)` with `ON DELETE CASCADE` |
| `withholdings.base_tax_id` | Nullable, only with `base = 'tax'`; `(base_tax_id, owner_id)` references `taxes` with `ON DELETE SET NULL (base_tax_id)` (migration 0034) |
| `invoice_taxes.key`, `invoice_withholdings.base_tax_key` | Document-local snapshot: `key` is `NOT NULL` and unique per invoice (backfilled `t1`, `t2`... by position); `base_tax_key` is set exactly when `base = 'tax'`. No foreign key to the catalog |
| `withholdings.subtrahend_kind`, `subtrahend_factor`; `invoice_withholdings.subtrahend_kind`, `subtrahend_factor`, `tax_unit_value` | Migration 0036. Kind is `none` / `fixed` / `tax_unit_factor` (CHECK), `NOT NULL DEFAULT 'none'`; existing rows with a `subtrahend` are backfilled `fixed`, the rest `none`. `subtrahend_factor` is set exactly for `tax_unit_factor` and is > 0; on document lines `tax_unit_value` (> 0) is set exactly for that kind too, while `subtrahend` keeps the resulting bolivar amount so conversion and the amount stay unchanged |
| `invoice_taxes.tax_id` | Nullable; `(tax_id, owner_id)` references `taxes` with `ON DELETE SET NULL (tax_id)` (PostgreSQL 15+) |

Composite foreign keys make cross-account references impossible even if a service bug slipped through. Money, quantity and rates are `DOUBLE PRECISION` to keep parity with the original `f64` rules (assumption A4).

Unique-constraint names are mapped back to error codes in `postgres/errors.rs`, so a race between the service check and the insert still answers 409 instead of 500.

## Ported business rules

| Original (`desktop/src/`) | New location | Notes |
| --- | --- | --- |
| `models::round_money` | `domain/money.rs` | `round(x * 100) / 100` |
| `Invoice::subtotal/taxes_total/total/total_in_rate_currency` | `domain/invoice.rs` (`InvoiceTotals`) | Every line rounded before summing; empty sums are `+0.0` |
| `DisplayTotals` | `domain/invoice.rs` | Ported with its tests; no endpoint uses it yet |
| `InvoiceService::prepare`, `billable_items` | `InvoiceInput::prepare`, `billable_items` | Same order as the contract (rules 1-8); rule 3 gets the client lookup result from the service; rule 9 is in `application/invoices.rs` |
| `repository::split_number`, `next_invoice_number` | `invoice_number_sequences` + `format_invoice_number` (`postgres/invoices.rs`, `domain/invoice.rs`) | Replaced by server-assigned, per-account fiscal / non-fiscal sequences (see Invoice direction) |
| `repository::normalize_document`, `filter` | `domain/client.rs`, `InvoiceFilterInput::prepare`, SQL in `postgres/invoices.rs` | Also strips `.` (contract) |
| `last_exchange_rate` | `postgres/invoices.rs` | Case-insensitive pair, latest by date then id |
| `ClientService::validate`, `is_plausible_email` | `ClientInput::prepare` | `document_type` is trimmed too (contract: "trim every field") |
| `TaxService::validate` | `TaxInput::prepare` | Inactive tax is never default |
| `SettingsService::save` | `SettingsInput::prepare` | Adds `locale`; unknown `theme` is now a 422 instead of falling back to dark |

## Internationalization

- Catalogs: `backend/locales/{es,en}.json`, embedded with `include_str!`. Keys are exactly the error codes (`ErrorCode::as_str`).
- `Accept-Language` is parsed with quality values (`fr, en;q=0.8` → `en`); unknown or missing falls back to `DEFAULT_LOCALE`.
- Placeholders `{number}`, `{count}`, `{email}`, `{name}`, `{description}`, `{document_type}`, `{document_number}`, `{file_name}`, `{max}` come from `ErrorParam`.
- Unit tests fail if any code lacks a message in any language, if a catalog has an unknown key, or if a message uses an unknown placeholder.
- Server logs are English and are not localized.

## Configuration

Names and defaults are constants in `src/infrastructure/config.rs` and match the contract.

| Variable | Default | Validation |
| --- | --- | --- |
| `DATABASE_URL` | required | — |
| `JWT_SECRET` | required | at least 32 bytes |
| `JWT_TTL_MINUTES` | `720` | positive integer |
| `BIND_ADDRESS` | `0.0.0.0:8080` | — |
| `CORS_ALLOWED_ORIGINS` | `http://localhost:8081` | comma separated; `*` allows any origin |
| `ATTACHMENTS_DIR` | `./storage/attachments` | created on startup |
| `EXPORTS_DIR` | `./storage/exports` | created on startup; finished export archives (`<id>.zip`) |
| `MAX_UPLOAD_BYTES` | `10485760` | positive integer, per file |
| `DEFAULT_LOCALE` | `es` | `es` or `en`, case-insensitive |
| `ADMIN_USERNAME`, `ADMIN_PASSWORD`, `ADMIN_DISPLAY_NAME` | removed | No longer read; the backend logs a warning when they are set. The first admin is created through the `/setup` flow |
| `RUST_LOG` | `info` | standard `tracing` filter |

`Config` implements `Debug` by hand so the secret and the database URL print as `<redacted>`.

## Security notes

- Passwords: Argon2id with the crate defaults, PHC string stored. Never logged.
- Tokens: HS256 JWT with `sub` (user id), `iat`, `exp`, zero leeway. The user is reloaded on every request, so roles are always current.
- Login: unknown user and wrong password return the same 401 body. For an unknown user a decoy Argon2 verification runs to keep the timing similar.
- Attachments: stored as `<uuid>.bin` under `ATTACHMENTS_DIR`; the storage adapter refuses any other name, so a stored name can never escape the directory. The original name is reduced to its last path segment without control characters and only used for display and `Content-Disposition`.
- Body limits: JSON bodies up to 1 MiB; the upload route allows up to `MAX_UPLOAD_BYTES × 20 + 64 KiB` per request and enforces `MAX_UPLOAD_BYTES` per file while streaming.

## Attachments flow

1. The service checks owner access and that the invoice belongs to the account before the body is read.
2. `MultipartUpload` (HTTP adapter, implements the `UploadSource` port) yields one `file` part at a time; other part names are ignored.
3. Each file is saved, then its row is inserted. If any file fails (too large, bad multipart, storage error), the files and rows already stored by that request are removed, so an upload is all-or-nothing.
4. Deleting an attachment or an invoice removes the rows in the database first, then the files. A file that cannot be deleted is logged and left behind.

## Invoice PDF

The PDF is titled "Recibo de pago" ("Payment receipt" in English). `GET /invoices/{id}/pdf` (readers allowed) loads the invoice, its client and the account settings through `InvoiceService::document`, and `infrastructure/pdf` renders it without extra crates:

- `document.rs`: minimal PDF 1.4 writer (text, filled rectangles, lines, xref table) with the two standard Helvetica fonts in `WinAnsiEncoding`; nothing is embedded.
- `fonts.rs`: glyph widths from the Adobe Core 14 AFM metrics, used to right-align amounts and wrap text. Characters outside Windows-1252 become `?`.
- `labels.rs`: Spanish and English labels; numbers and dates mirror the web `Intl` formats (`es-VE`, `en-US`).
- `invoice.rs`: US Letter layout. Long descriptions and notes wrap; the items table continues on new pages with its header repeated; every page gets a footer with "page N of M".

The language is the account `locale`, not `Accept-Language`, so the document reads the same for the owner and for readers.

## Invoice status

`InvoiceStatus` (`domain/invoice.rs`) stores and serializes the exact strings `PENDIENTE`, `PAGADA`, `ANULADA`. Migration `0003_invoice_status` adds `invoices.status` with default `PENDIENTE` and a `CHECK` on the three values. `InvoiceDraft` has no status, so create and update never touch it; `InvoiceService::set_status` (owner only) is the only writer.

## Invoice direction

`InvoiceDirection` (`domain/invoice.rs`, serde lowercase `issued` / `received`, default `issued`) separates receivables (Cobrar, the existing invoices) from payables (Pagar, invoices suppliers sent to the account) in one `invoices` table. Migration `0006_invoice_direction` adds `invoices.direction` and `invoice_exports.direction` (both default `issued`, so existing rows stay valid), replaces the `invoices_number_key` constraint with partial unique indexes (same name kept for issued, `invoices_received_number_key` for received, both mapped to `invoice.number_duplicated` in `postgres/errors.rs`) and adds an `(owner_id, direction, date)` index.

- The counterparty of both directions is a `clients` row; `invoice_number` of a received invoice is the supplier's own and is required (`invoice.number_required`, already enforced by `InvoiceInput::prepare` for every invoice).
- Note numbering: issued invoices (collection notes) carry `fiscal` (default true; received are forced fiscal, also by a CHECK). `InvoiceRepository::create` (and `insert_invoice`, shared with `record_run_with_invoice`) assigns the number of EVERY note inside the insert transaction from `invoice_number_sequences (owner_id, direction, fiscal, last_value)` (migration `0033` added `direction` to the key): `INSERT ... ON CONFLICT DO UPDATE SET last_value = last_value + 1 RETURNING`, lazily seeded with the highest trailing digit run (max 18 digits) among the owner's invoices of that direction and kind. Payment notes (received) use `(owner, 'received', true)` and format `000001` (no prefix); a client-sent `invoice_number` is ignored for both directions. The counter row stays locked until commit, so concurrent creations serialize. Format in `domain::invoice::format_invoice_number`: `000001` fiscal, `NF-000001` non-fiscal; the existing unique index `(owner_id, invoice_number) WHERE issued` covers both sequences. `next_sequence_value(owner, direction, fiscal)` is the read-only preview behind `GET .../next-number?direction=&fiscal=` (received ignores `fiscal`). Update never touches a number or `fiscal`, for either direction. A duplicate during recurring generation can only be a legacy clash: it is not retried in-call (the rollback would repeat it) and the period is retried on the next tick.
- Supplier reference and payment info: payment notes keep the supplier's own invoice number in `invoices.supplier_reference` (migration `0033`; CHECK: NULL for issued, non-blank for received; unique `(owner_id, client_id, supplier_reference)` WHERE received via `invoices_received_reference_key`, mapped to `SupplierReferenceDuplicated`; `invoices_received_number_key` is now unique `(owner_id, invoice_number)` WHERE received). `InvoiceInput::prepare` requires it for received (`SupplierReferenceRequired`) and `InvoiceService::prepare` checks it with `supplier_reference_exists`; it is editable on update. The same migration moved the old hand-typed numbers there and renumbered existing payment notes per account by `(date, id)` (index dropped first to avoid transient collisions) and seeded the received counters; `numbering.rs` proves it by migrating a scratch database to 0032, inserting legacy rows and running the rest. The invoice number filter also matches `supplier_reference`. `InvoiceView.payment` (`InvoicePayment { date, reference }`) is the latest linked bank movement (`invoice_bank_links` -> `bank_movements`, by `booked_on` then id) taken by a `LEFT JOIN LATERAL` in the shared view query, so lists stay one query; it feeds the status stamp of the PDF through `InvoiceDocument.view`.
- Recurring templates carry `fiscal` (`recurring_invoices.fiscal`, migration `0032`, default true so existing templates stay fiscal; optional in requests, always in the DTO, editable on update). `InvoiceTemplate::to_input_in` passes it as the generated input's `fiscal`, so the generator and manual "generate now" take the number from the fiscal or the `NF-` sequence through the same `insert_invoice` path.
- `InvoiceRepository::number_exists` takes the direction and client: issued ignores the client (per-account uniqueness), received checks the same supplier. `last_exchange_rate` and `list` are scoped by direction; `InvoiceFilterInput` defaults to `issued`.
- Direction is immutable: `InvoiceService::update` loads the stored invoice and overrides the input direction with the stored one; the `UPDATE` statement never writes the column.
- Exports: `ExportService::request` takes a direction and answers `404 invoice.not_found` when any id is missing or of another direction. `dedupe_key` is `<direction>:<sorted ids>` (md5 of it in the table), so the same ids never dedupe across directions; `Export` and its JSON carry `direction`. Labels and file names depend on the direction (`DirectionTexts` in `pdf/labels.rs`, `ReceivedExportLabels` in `export/archive.rs`): a received PDF is titled "Factura recibida" / "Received invoice", swaps the parties (header block = supplier from the client row, labelled "PROVEEDOR" / "SUPPLIER"; second block = account settings, labelled "FACTURADO A" / "BILLED TO") and keeps the same layout, footer "Factura recibida {number} · …" and file name `factura-recibida-<number>.pdf` / `received-invoice-<number>.pdf`. Received archives and their workbook are named `facturador-pagar-<ts>` (es) / `facturador-payables-<ts>` (en) by `domain::export::base_name`; `NewExport::new` takes the account language and stores that name in `invoice_exports.file_name` at request time (`ExportService` reads the account settings for it), while the worker writes the workbook name from `ExportBundle.direction` and the settings locale. Inside it the counterparty column is "Proveedor" / "Supplier", an unnamed supplier folder is `proveedor-<id>` / `supplier-<id>` and the PDF suffix is `_factura.pdf` / `_invoice.pdf`. Issued names and labels are unchanged. The issued PDF draws no label on the header block and is unchanged.

## Invoice exports (queue)

`POST /invoices/export` (readers allowed) goes to `ExportService::request`: it validates the selection (1..=500 distinct ids, all in the account, optional `local_timestamp`), stores a job in `invoice_exports` (migration `0004_invoice_exports`) and wakes the worker, then answers `202`. A partial unique index on `(owner_id, requested_by, dedupe_key) WHERE state IN ('queued', 'running')`, with `dedupe_key = md5(sorted ids)`, makes the request idempotent: an identical request while the first is in flight returns that job.

The queue is the table itself. `infrastructure/export/queue.rs` runs one worker loop per backend process (`main.rs`), woken through a `tokio::sync::Notify` on every enqueue and polling every 5 s as a fallback. `ExportWorker::run_once`:

1. `claim`: fails running jobs whose lease expired after the last of 3 attempts (`export.attempts_exhausted`), then takes the oldest queued job, or a running one whose 10-minute lease expired, with `FOR UPDATE SKIP LOCKED`, sets it `running`, extends the lease and increments `attempts`. Several processes can share the queue.
2. Loads the invoices that still exist (request order), their clients, the account settings and the attachment rows. None left: failed with `export.invoices_missing`.
3. `LocalExportArchiver::write` streams the archive on a blocking thread to `<EXPORTS_DIR>/<id>.<attempt>.<uuid>.part`, fsyncs it and renames it to `<EXPORTS_DIR>/<id>.<attempt>.zip`.
4. `complete` / `fail` only apply when the job is still `running` with the same attempt number. Internal errors go back to the queue until the third attempt; `export.archive_too_large` fails at once. When `complete` refuses (the job was deleted, or another attempt took it over after the lease expired), the attempt removes its own file.

So a job can run again after a crash or a lost lease, a late attempt never replaces the file of the attempt that completed the job (each attempt has its own file and the export stores the winning attempt number), and a deleted job leaves nothing behind. `GET /exports/{id}/download` streams `<id>.<attempts>.zip` from disk in 64 KiB chunks.

Retention: the same worker loop runs `ExportWorker::expire_due` at start and every minute. It marks `expired` every `finished` export whose `finished_at` is older than 48 hours (`EXPORT_RETENTION_HOURS`, migration `0005_export_expiry`), deletes their files, and removes `.part` files untouched for 20 minutes (twice the lease: attempts that crashed or panicked). Downloads of an expired export answer `410 export.expired`; the row stays until its user deletes it.

`infrastructure/export`:

- `zip.rs`: streaming ZIP writer over any `Write`: each file is deflated (`flate2`) in 64 KiB chunks while its CRC-32 (`crc32fast`) is computed, then a data descriptor carries CRC and sizes. UTF-8 names, folder entries. No ZIP64: over 4 GiB or 65 535 entries the job fails with `export.archive_too_large`.
- `xlsx.rs`: minimal Office Open XML workbook (inline strings, numeric money/rate/date cells, bold frozen header row with autofilter, text cut at Excel's 32 767 characters). Built in memory (bounded by 500 invoices).
- `archive.rs`: layout and naming in the account `locale` (see the API contract). In memory at any time: the workbook, one receipt PDF and one 64 KiB attachment chunk.
- `files.rs`: archive files on disk; `queue.rs`: the worker loop.

## Bank statements

Importing a statement (or a bank-sync run) stores each row once per bank account. The idempotency key is `bank_movements.fingerprint`, enforced by `UNIQUE (bank_account_id, fingerprint)` with `ON CONFLICT DO NOTHING`:

- `fingerprint = sha256_hex(booked_on|reference|amount_cents|occurrence)`, lowercase hex. The running balance is deliberately not part of it: BanescOnline lists a day's movements in a different order depending on when the export is pulled, so every row's balance changes and a balance-based key stored the same movement again.
- `occurrence` is the 0-based position of the row among the rows of the same file that share date, reference and amount. Two identical charges of one file (two MOVISTAR payments of the same amount) keep different keys and are both stored; a later file that carries only the first one dedupes against it, and one that carries both stores only the second.
- Limitation: a movement that is genuinely repeated across files cannot be told from a re-export of the same row. The index only separates repeats inside one file.
- Migration `0039_bank_movement_fingerprint` recomputes every key with `encode(sha256(convert_to(..., 'UTF8')), 'hex')` (a test compares it with the Rust function). First it deletes the cross-import duplicates: within each (account, date, reference, amount) group a row of a later import is deleted when an earlier import already holds that occurrence; same-import repeats stay. It raises an exception, changing nothing, if any row to delete is not `UNMATCHED` or has an `invoice_bank_links` row. For each affected import `rows_inserted` drops and `rows_duplicated` grows by the number of rows deleted, so the counters match what the new code would have recorded.
- Migration `0040_invoice_amounts_in` adds `invoices.amounts_in` (`invoice` | `base`, default `invoice`, CHECK) and `invoice_items.base_unit_price` (nullable). `AmountsIn` and `convert_base_price` live in `domain/amounts_in.rs` and are shared by notes (`InvoiceInput::prepare` derives `unit_price` from the base price) and recurring templates (`to_input_in` sends `amounts_in = base` with the template price as `base_unit_price`, so both paths round identically).
- Migration `0041_attach_pdf` adds `attach_pdf BOOLEAN NOT NULL DEFAULT true` to `invoices` and `recurring_invoices`. `InvoiceInput.attach_pdf` and `RecurringInput.attach_pdf` are `Option<bool>`: `None` is `true` on create, and `InvoiceService::update` resolves `None` to the stored value (so clients unaware of the flag keep it). `InvoiceMailService::compose` attaches the PDF only when the note's flag is set and always the `send_by_email` files; `dispatch` fails with `invoice.email_nothing_to_send` (422) before the claim when there is neither, for both modes. The recurring generator copies the template flag onto the generated note (`to_input_in` leaves it `None`; `try_issue` sets it) and records that error on the run as `email_status = skipped`, `error = nothing_to_send`, without failing the run or touching the template.
- sqlx 0.9 applies pending migrations in version order even when a higher version is already applied (it only fails when an applied version is missing from the binary), so 0039 may be merged before or after 0034-0038.

## Exchange rate direction

`exchange_rate` is invoice-currency units per 1 rate-currency unit (`1 USD = 36.50 VES`), and `total_in_rate_currency = total / exchange_rate`. Migration `0002_invert_exchange_rate` inverts rates stored with the previous direction (`1 VES = 0.0274 USD`), which keeps every converted total unchanged.

USDT (migration `0037_usdt_currency`): currency codes are 3 to 4 ASCII letters (`CURRENCY_CODE_LENGTHS` in `domain/exchange_rate.rs`, used by the rate pair parser and the bank account currency). Currency columns are `TEXT` without length checks (invoices, settings, bank accounts, withholding subtrahend, exchange_rates), so only the `exchange_rates.source` CHECK was widened (adds `BINANCE_P2P`). Notes can be issued in USDT, or in VES referenced to USDT (`exchange_rate` = VES per 1 USDT). They are internal control documents: no BCV obligation and no IGTF. Rounding: amounts round to 2 decimals; `exchange_rate` keeps the full `f64` precision sent and stored. `invoices.exchange_rate_source` (nullable, additive) snapshots where the rate came from (`bcv`, `frankfurter`, `binance_p2p`), sent optionally by the client from the suggested quote; an unknown value is `422 invoice.exchange_rate_invalid`, and it is dropped when the note needs no rate.

Rate sources: any pair with USDT goes to Binance P2P (`BinanceP2pRateProvider`), otherwise pairs with VES use the BCV and the rest Frankfurter. Binance P2P supports only `USDT/VES` (and `VES/USDT` by inversion); other USDT pairs are `unsupported_pair`. The rate is the median of the `data[].adv.price` values of the first page (10 ads) from `POST BINANCE_P2P_URL` (default `https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search`, body `{"asset":"USDT","fiat":"VES","tradeType":"BUY","page":1,"rows":10,"payTypes":[],"publisherType":null}`). That endpoint is public but undocumented and can change without notice, hence the configurable URL; it honours `EXCHANGE_RATE_TIMEOUT_SECONDS`, and a non-2xx, empty `data` or unparsable price is `source_unavailable` (the rate is typed by hand). `RATE_PAIRS` defaults to `USD/VES,EUR/VES,USD/EUR,USDT/VES`. Parser fixture: `backend/tests/fixtures/binance_p2p.json`.

## Binance account sync

`infrastructure/binance` (`HttpBinanceClient`, port `BinanceAccountClient`) reads a Binance account with a read-only API key; the domain side is `domain/binance.rs`. Provider `binance` (bank code `9901`, USDT account, migration 0038) stores `apiKey`/`apiSecret` sealed like the bank logins (the key as `username`, the secret as `password` of `SyncCredentials`). Base URL: `BINANCE_API_URL` (default `https://api.binance.com`, timeout 20 s).

- Requests: GET with `recvWindow=10000`, `timestamp`, `signature` = lowercase hex HMAC-SHA256 of the query string under the secret, and header `X-MBX-APIKEY`. 429 is retried up to 3 times with doubling backoff (honoring `Retry-After`, capped at 30 s); 418 is never retried. Errors use fixed texts and Binance's numeric code, never the URL (it carries the signature).
- Save-time check: `GET /sapi/v1/account/apiRestrictions`; `enableWithdrawals`, `enableInternalTransfer`, `permitsUniversalTransfer`, `enableSpotAndMarginTrading`, `enableMargin` or `enableFutures` rejects the key (`bank_sync.binance_key_not_read_only`). An absent flag counts as off.
- Movements (USDT only; windows of 90 days, 30 for C2C; paginated): deposits `/sapi/v1/capital/deposit/hisrec` (status 1, credit, reference `txId` else `id`); withdrawals `/sapi/v1/capital/withdraw/history` (status 6; one debit of amount plus `transactionFee`, so the row equals what left the account; reference `id`; time `completeTime` else `applyTime`, UTC); Binance Pay `/sapi/v1/pay/transactions` (sign of `amount`; reference `orderId` else `transactionId`; no paging, so a full page splits the window); C2C `/sapi/v1/c2c/orderMatch/listUserOrderHistory` for BUY (credit) and SELL (debit) with `orderStatus` COMPLETED, reference `orderNumber`, description `P2P SELL 100 USDT @ 1084.50 VES`. Amounts are decimal strings parsed exactly and rounded half up to cents. These paths and field names come from Binance's public docs and are not verified against the live API.
- Sync path: `BankSyncEngine::start_attempt` sees a `binance` config after `begin_attempt` and calls `run_binance` instead of publishing a job. It re-checks the key, reads from one day before the last successful run (90 days on the first), maps rows with `domain::binance::statement_rows` (no balance, `booked_on` = UTC date; synthetic `raw_text` = one canonical JSON object per line, sorted by time, kind, reference) and goes through `finish_import` (the same success bookkeeping as a worker result) or `fail_with` (the same retry and suspension policy). Dedup is the usual file hash plus the row fingerprint. The call runs inline in the dispatcher tick.
- Tests: `backend/tests/binance` (axum stub, no network), `tests/application/bank_sync_service.rs`.

## Tax unit registry

`TaxUnitService` (`application/tax_units.rs`) keeps the U.T. history in the global, append-only `tax_units` table (`valid_from` UNIQUE, `value > 0`). The port `TaxUnitRepository` has `list`, `insert`, `value_on(date)` (greatest `valid_from` <= date) and `delete`; the Postgres adapter is `postgres/tax_units.rs`. Reads are open to any signed-in user; `create` and `delete` use the same `require_admin` guard as backups (`access.admin_required`). `value_on` fails with `tax_unit.unavailable` when no entry covers the date, so callers can never get a silent 0. A duplicate `valid_from` maps from the `tax_units_valid_from_key` constraint to `tax_unit.date_duplicated`. Deletion is unconditional for now because no document references an entry yet: a later phase snapshots the U.T. value into each document, which keeps deletes safe by design. Endpoints are in `api-contract.md`.

## Contract interpretations

These are choices where the contract was silent; none changes a path, a JSON shape or a documented status.

| Topic | Behavior |
| --- | --- |
| Missing JSON fields | Treated as empty (`""`, `0`, `[]`), so they produce the documented 422 instead of a 400. Wrong JSON types are still 400. `active` defaults to `true` for taxes. |
| Extra error codes | `request.invalid_path` (400), `request.body_too_large` (413), `route.not_found` (404) |
| Filter date errors | Split into `invoice.filter_date_from_invalid` and `invoice.filter_date_to_invalid` so the message names the field |
| `tax_id` not in the account | Stored as `null` (the invoice keeps the copied name and rate) instead of failing |
| Check order on updates | 404 for a missing id comes before 422 validation |
| Ordering | Clients and taxes by `lower(name)`, then id; users and shared accounts by username |
| Settings default `locale` | Always `es` as written in the contract, independent of `DEFAULT_LOCALE` |
| `Content-Disposition` | `attachment; filename="<ascii>"`; non-ASCII names add `filename*=UTF-8''<percent-encoded>` |
| Timestamps | RFC 3339 UTC with second precision (`2026-11-20T10:00:00Z`) |

## Testing

| Suite | Location | What it covers |
| --- | --- | --- |
| Domain unit tests | `#[cfg(test)]` modules in `src/domain/` | Totals and per-line rounding (ported desktop tests), numbering, normalization, every validation rule |
| Adapter unit tests | `src/infrastructure/` | Config parsing, catalogs completeness, `Accept-Language`, Argon2id, JWT expiry, storage naming, `Content-Disposition` |
| Application tests | `tests/application/` | Services with in-memory fakes (`fakes.rs`): owner/reader/stranger rules, admin-only users, grants, revoke, scoping by id, uploads rollback |
| HTTP integration | `tests/http/` | Router via `tower::ServiceExt::oneshot` against real PostgreSQL: status codes, JSON bodies, `es`/`en` messages, persisted rows and files |

HTTP tests need `TEST_DATABASE_URL` and print a skip message when it is unset. They create users with a random prefix, so they can run in parallel and repeatedly against the same database. Rows are left in that database; files go to a temporary directory that each test removes.

## Known limitations

- No password change, user deactivation or deletion (assumption A4). A token stays valid until it expires.
- Argon2 runs on the async worker thread; fine for this load, move it to `spawn_blocking` if logins become frequent.
- Attachments use the local filesystem, so running more than one backend instance needs a shared volume.
- Money uses `f64` with per-line rounding for parity with the desktop app; switching to decimals would be a schema and contract change.

### Tax unit subtrahend

`SubtrahendKind { None, Fixed, TaxUnitFactor }` (`domain/withholding.rs`, serialized `none` / `fixed` / `tax_unit_factor`) is structured on purpose: there is no expression engine. `SubtrahendKind::infer` keeps older clients and stored templates working (an amount without a kind is `fixed`). `tax_unit_subtrahend(ut, rate, factor) = round_money(ut * rate / 100 * factor)`.

`InvoiceInput::prepare` stays synchronous and pure: for a `tax_unit_factor` line it validates the factor (`invoice.withholding_invalid`) and computes `subtrahend` in VES/Bs from `InvoiceWithholdingInput.tax_unit_value`, ignoring any sent `subtrahend*`; it checks VES is convertible even when no U.T. is known yet (recurring templates are validated before any run, and keep only kind and factor). `InvoiceService::prepare` (create, update and `generated_draft`, so recurring generation too) first calls `resolve_tax_unit`: when any line is `tax_unit_factor` and the date parses, it reads `TaxUnitService::value_on(date)` (`tax_unit.unavailable` when none) and overwrites `tax_unit_value` on every line (`None` for other kinds), so the server value is authoritative and the HTTP request has no `tax_unit_value` field. The PDF (`pdf/invoice.rs`, `subtrahend_tax_unit` label) spells out `U.T. x % x factor = amount` for those rows.

### System mail (migration `0045_system_mail_settings`)

`system_mail_settings` is a single row (`id BOOLEAN ... CHECK (id)`) with the SMTP settings and a sealed password (`SecretCipher`). `SystemMailSettingsRepository` (`get`/`save`/`seed`) is implemented by `PgSystemMailRepository`. `SystemMailer` (application) implements the `Mailer` port: it caches the mailer the `MailerFactory` builds from the stored row (`refresh()`); it is unavailable (`available() == false`, `send` -> `mfa.email_unavailable`) while there is no row or it is disabled. `Ports.mailer` is that `SystemMailer` in production (`SecurityOptions.mailer: None`), shared by `MfaService`, `SmtpService` (fallback) and notices; tests may pass `Some(fake)` instead. `SystemMailService::update` validates with `AccountSmtpInput::prepare`, checks the host (`smtp::ensure_host_allowed`, shared with `SmtpService`), seals with `smtp::seal_settings` (shared: keep password unless a new one or `clear_password`; a new host/user needs a new password) and calls `refresh()`, so a save needs no restart. The runtime build does not re-check private hosts (an administrator or the environment seeded it). `main.rs::load_system_mail` seeds from `SMTP_*` once (`SeedOutcome`) and logs the ignored-env warning at every startup while the row exists. The cache is per process (one backend instance).
