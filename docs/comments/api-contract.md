# API contract v1

Single source of truth shared by `backend/`, `web/` and `desktop/`. The Bruno collection in `docs/api/` must match it request by request.

## Conventions

- Base path: `/api/v1`. JSON bodies (`Content-Type: application/json`) except attachment uploads (multipart) and downloads (raw bytes).
- Authentication: `Authorization: Bearer <token>` on every endpoint except `GET /health` and `POST /auth/login`.
- Language: clients send `Accept-Language: es` or `Accept-Language: en`. Every error `message` is localized with it. Unknown or missing language falls back to `DEFAULT_LOCALE` (default `es`).
- Ids are 64-bit integers. Dates are `YYYY-MM-DD`. Timestamps are RFC 3339 UTC.
- Money fields are JSON numbers. Every computed money value is rounded to cents per line before it is summed (same rule as the original desktop app: `round_money(x) = round(x * 100) / 100`).

### Error envelope

```json
{ "error": { "code": "invoice.number_duplicated", "message": "Ya existe una factura con el número \"000001\"" } }
```

| Status | When |
| --- | --- |
| 400 | Malformed request (bad JSON, bad query value, bad multipart) |
| 401 | Missing, invalid or expired token; wrong credentials on login |
| 403 | Authenticated but not allowed (not admin; write on an account you only read; no access to the account) |
| 404 | Resource does not exist inside the addressed account |
| 413 | Uploaded file or request body larger than the configured limit |
| 409 | Uniqueness conflict (username, client document, invoice number, tax name, duplicated grant) or delete blocked (client with invoices) |
| 422 | Validation error (business rules) |
| 500 | Unexpected error (message is generic, details only in server logs) |

Clients show `error.message` as-is. On 401 clients drop the session and go back to login.

## Users and auth

`User`:

```json
{ "id": 1, "username": "admin", "display_name": "Administrator", "role": "admin", "created_at": "2026-11-20T10:00:00Z" }
```

`role` is `admin` or `user`. `UserSummary` is `{ "id", "username", "display_name" }`.

| Method | Path | Body | Response |
| --- | --- | --- | --- |
| GET | `/health` | | `200 { "status": "ok" }` |
| POST | `/auth/login` | `{ "username", "password" }` | `200 { "token", "expires_at", "user": User }` |
| GET | `/me` | | `200 User` |
| GET | `/users` | | `200 [User]` ordered by username. Admin only (403 otherwise) |
| POST | `/users` | `{ "username", "display_name", "password", "role" }` | `201 User`. Admin only |
| PUT | `/users/{id}/status` | `{ "disabled" }` | `200 User`. Admin only. Deactivating revokes all the user's sessions |
| PUT | `/users/{id}/password` | `{ "password" }` | `200 User`. Admin only. Revokes sessions, sets `must_change_password` |
| PUT | `/users/{id}/admin` | `{ "granted" }` | `200 User`. Admin only. `422 users.admin_role_fixed` for a pure admin |
| PUT | `/me/password` | `{ "current_password", "new_password" }` | `200 User`. Clears `must_change_password`, ends other sessions |

`User` also carries `admin_granted`, `can_admin`, `disabled` and `must_change_password`. Guards: `403 users.self_action_forbidden` (no self-deactivation, self admin removal or self reset through the admin endpoints), `409 users.last_admin` (at least one active admin always remains, enforced under a lock), `404 user.not_found`. A deactivated account answers `403 auth.account_disabled` on sign-in (after the password is verified); its sessions are revoked, so old tokens answer `401 auth.token_invalid`. While `must_change_password` is true every authenticated endpoint except `GET /me`, `PUT /me/password`, `POST /auth/refresh` and `POST /auth/logout` answers `403 auth.password_change_required`. Users with a verified email get a localized notice for each of these changes.

Rules:

- Username is trimmed and lowercased; 3 to 32 characters from `a-z`, `0-9`, `.`, `_`, `-`. Duplicated username: 409.
- Display name is trimmed and required.
- Password: at least 8 characters. Stored only as an Argon2id hash.
- `role` must be `admin` or `user`.
- Login with an unknown user or wrong password returns the same 401 message (no user enumeration).
- First run: when no active admin exists the backend logs a one-time token; `GET /setup/status` returns `{ "needs_setup" }` and `POST /setup/admin { token, username, display_name, password }` creates the first pure admin (`403 setup.token_invalid`, `409 setup.already_done`, `429 auth.rate_limited`). The old `ADMIN_*` environment variables are gone.

## Accounts and shared access

Every user owns exactly one account whose id is the user id. All business data (clients, taxes, invoices, attachments, settings) belongs to one account.

| Method | Path | Body | Response |
| --- | --- | --- | --- |
| GET | `/accounts` | | `200 [{ "owner": UserSummary, "permission": "owner" \| "full" \| "read" }]`: the caller's own account first, then the accounts shared with the caller ordered by username |
| GET | `/accounts/{account_id}/grants` | | `200 [{ "reader": UserSummary, "level": "read" \| "full", "created_at" }]`. Owner or full grantee |
| POST | `/accounts/{account_id}/grants` | `{ "username", "level"? }` | `201 { "reader", "level", "created_at" }`; `level` defaults to `read` |
| PUT | `/accounts/{account_id}/grants/{reader_id}` | `{ "level" }` | `200 { "reader", "level", "created_at" }` |
| DELETE | `/accounts/{account_id}/grants/{reader_id}` | | `204` |
| GET, POST | `/me/grants` | same as above | The caller's own account (`account_id` = caller) |
| PUT, DELETE | `/me/grants/{reader_id}` | same as above | The caller's own account |

Levels: `read` (read-only) or `full` (everything the owner can do with the account, including managing its grants, mail senders, bank and Binance credentials and settings). `permission` in `/accounts` is `owner`, `full` or `read`; the web treats `full` like `owner`.

Rules:

- Granting the account to its owner or to yourself: 422 `grant.self`. Unknown username: 404. Already granted: 409. Unknown level (not `read`/`full`): 422 `grant.level_invalid`.
- Revoking or changing a user who has no grant: 404 `grant.not_found` (this includes the owner, who is not a grant). Changes take effect on the grantee's next request.
- Managing grants needs write access: a `read` grantee gets 403 `access.read_only`, except that any grantee may remove their own grant (leave the account) with `DELETE`.
- A `read` grantee can call every `GET` below on the shared account. Any `POST`, `PUT` or `DELETE` on an account where the caller has only `read`: 403 `access.read_only`. No access at all: 403 `access.denied`. A pure admin: 403 `access.business_forbidden`.

## Account resources

Every path below is prefixed with `/accounts/{account_id}`.

### Settings

`Settings`:

```json
{
  "currency_code": "USD", "currency_symbol": "$", "theme": "dark", "locale": "es",
  "issuer_name": "", "issuer_document": "", "issuer_address": "", "issuer_phone": "", "issuer_email": ""
}
```

| Method | Path | Body | Response |
| --- | --- | --- | --- |
| GET | `/settings` | | `200 Settings` (defaults above when never saved) |
| PUT | `/settings` | `Settings` | `200 Settings` as stored |

Rules: every text is trimmed; `currency_code` is uppercased; code and symbol are required (422); `theme` is `dark` or `light`; `locale` is `es` or `en` (422 otherwise). Changing the currency never alters existing invoices.

### Clients

`Client`:

```json
{ "id": 1, "name": "Acme", "document_type": "RIF", "document_number": "J-123", "email": "", "phone": "", "address": "", "city": "", "invoice_count": 0 }
```

Request body: the same fields without `id` and `invoice_count`.

| Method | Path | Response |
| --- | --- | --- |
| GET | `/clients` | `200 [Client]` ordered by name |
| POST | `/clients` | `201 Client` |
| PUT | `/clients/{id}` | `200 Client` |
| DELETE | `/clients/{id}` | `204` |

Rules (ported from `desktop/src/services/client_service.rs`): trim every field; uppercase `document_number`; name required (422); document number required (422); non-empty email must be plausible (422); `document_type` + `document_number` unique inside the account (409); deleting a client that has invoices: 409 with the invoice count in the message.

### Taxes

`Tax`: `{ "id": 1, "name": "IVA", "rate": 16.0, "is_default": true, "active": true }`. Request body without `id`.

| Method | Path | Response |
| --- | --- | --- |
| GET | `/taxes` | `200 [Tax]` ordered by name |
| POST | `/taxes` | `201 Tax` |
| PUT | `/taxes/{id}` | `200 Tax` |
| DELETE | `/taxes/{id}` | `204` (invoices keep their copied name and rate) |

Rules: trimmed name required (422); rate finite and within 0..=100 (422); an inactive tax is stored with `is_default = false`; name unique inside the account, case-insensitive (409).

### Withholdings

`Withholding`: `{ "id": 1, "name": "Ret. IVA", "rate": 75.0, "base": "tax", "base_tax_id": 1, "subtrahend": null, "subtrahend_currency_code": null, "subtrahend_currency_symbol": null, "subtrahend_kind": "none", "subtrahend_factor": null, "is_default": false, "active": true }`. Request body without `id`; `GET/POST /withholdings`, `PUT/DELETE /withholdings/{id}` like taxes.

`base` is `subtotal`, `taxes` (the total of the invoice taxes) or `tax` (one specific tax, for example 75 % or 100 % of the VAT). A `tax` base needs `base_tax_id`, a tax of the same account: missing or not positive is `422 withholding.base_tax_required`, a tax of another account or a missing one is `404 tax.not_found`. For the other bases `base_tax_id` is ignored and stored as `null`. Deleting the catalog tax sets `base_tax_id` to `null` (`ON DELETE SET NULL`); that withholding then reports `withholding.base_tax_required` the next time it is saved and must not be applied until edited.

Subtrahend kinds (`subtrahend_kind`, `none` | `fixed` | `tax_unit_factor`; a missing value is inferred: `fixed` when a non-zero `subtrahend` is sent, else `none`, so older clients keep working):

- `none`: no subtrahend; `subtrahend*` and `subtrahend_factor` are stored as `null`.
- `fixed`: the existing `subtrahend` + `subtrahend_currency_code` + `subtrahend_currency_symbol` rules (`withholding.subtrahend_invalid`, `withholding.subtrahend_currency_required`); a missing or zero amount stores kind `none`.
- `tax_unit_factor`: the ISLR subtrahend `sustraendo = U.T. * (rate / 100) * factor`, in bolivares. `subtrahend_factor` must be a finite number greater than 0, else `422 withholding.factor_invalid` (clients default it to 83.3334). The fixed amount and currency fields are ignored and stored as `null`.

Invoices and recurring templates never use the catalog ids for the calculation. Each invoice tax line has a document-local `key`, and an invoice withholding line of base `tax` points to it with `base_tax_key`:

```json
"taxes": [ { "id": 1, "tax_id": 1, "key": "t1", "name": "IVA", "rate": 16.0, "amount": 160.0 } ],
"withholdings": [ { "id": 1, "withholding_id": 1, "name": "Ret. IVA", "rate": 75.0, "base": "tax", "base_tax_key": "t1",
                    "subtrahend": null, "subtrahend_currency_code": null, "subtrahend_currency_symbol": null,
                    "subtrahend_converted": null, "subtrahend_kind": "none", "subtrahend_factor": null, "tax_unit_value": null,
                    "amount": 120.0 } ]
```

Invoice withholding lines snapshot the kind. For `tax_unit_factor` the server, on create, update and recurring generation, resolves the U.T. in force on the invoice issue date (`TaxUnitService::value_on`; no value for the date is `422 tax_unit.unavailable`, never 0), and stores `tax_unit_value` (the U.T.), `subtrahend_factor`, and `subtrahend = round(U.T. * rate / 100 * factor, 2)` with `subtrahend_currency_code = "VES"` and `subtrahend_currency_symbol = "Bs"`. Whatever a client sends as `subtrahend*` or `tax_unit_value` for that kind is ignored (`tax_unit_value` is not a request field). The usual conversion rules apply to that VES amount, so on an invoice whose currency and rate currency are both not VES the request fails with `422 invoice.subtrahend_currency_unavailable`. `amount = max(round(base * rate / 100 - subtrahend_converted), 0)` as before. Example: U.T. 43, 3 %, factor 83.3334 gives a subtrahend of `107.50`; on a base of 10 000 Bs the withholding is `300 - 107.50 = 192.50`; a base of 1 000 Bs gives `0`. A line with kind `tax_unit_factor` and a missing or invalid `subtrahend_factor` is `422 invoice.withholding_invalid`. `fixed` and `none` lines compute exactly as before.

Request bodies (invoices and recurring templates): `taxes: [{ tax_id | null, key?, name, rate }]` and `withholdings: [{ withholding_id | null, name, rate, base, base_tax_key?, subtrahend?, ... }]`. `key` is optional: a missing or blank key becomes the first free `t<position>` (`t1`, `t2`... by position), and a sent key is trimmed. Keys must be unique within the document and at most 64 characters (`422 invoice.tax_key_invalid`). `base_tax_key` is required when `base` is `tax` and must match a `key` of the same document (`422 invoice.withholding_base_tax_invalid`, param `name`); for other bases it is dropped (`null`). Amount of a `tax` base: `max(round(tax_line_amount * rate / 100) - subtrahend_converted, 0)`, rounded to cents. Old recurring templates without `key` / `base_tax_key` or without `subtrahend_kind` / `subtrahend_factor` still load (a stored amount without a kind is `fixed`). A recurring template keeps only the kind and the factor of a `tax_unit_factor` line (never an amount or a U.T.): each generated invoice resolves the U.T. on its own date, and a missing U.T. fails that run with `tax_unit.unavailable`. The PDF labels such a row "Ret. IVA (75 % de IVA)" ("of IVA" in English). A `tax_unit_factor` row spells the figures out: "Ret. ISLR (3 % - sustraendo U.T. 43,00 × 3 % × 83,3334 = Bs 107,50)" ("subtrahend T.U. 43.00 × 3% × 83.3334 = Bs 107.50" in English).

### Invoices

`Invoice`:

```json
{
  "id": 1, "direction": "issued", "invoice_number": "000001", "date": "2026-11-20",
  "client_id": 1, "client_name": "Acme", "client_document_type": "RIF", "client_document_number": "J-123",
  "notes": "",
  "currency_code": "VES", "currency_symbol": "Bs", "exchange_rate": 40.0,
  "rate_currency_code": "USD", "rate_currency_symbol": "$", "amounts_in": "invoice",
  "items": [ { "id": 1, "description": "Service", "quantity": 2.0, "unit_price": 2000.0, "base_unit_price": null, "subtotal": 4000.0 } ],
  "taxes": [ { "id": 1, "tax_id": 1, "key": "t1", "name": "IVA", "rate": 16.0, "amount": 640.0 } ],
  "subtotal": 4000.0, "taxes_total": 640.0, "total": 4640.0, "total_in_rate_currency": 116.0,
  "attachment_count": 0, "status": "PENDIENTE"
}
```

`direction` is `issued` (receivable, Cobrar: the invoices the account sends) or `received` (payable, Pagar: invoices a supplier sent to the account; `client_id` is then the supplier, a row of `clients`). Create accepts an optional `direction` (default `issued`); it is immutable, so `PUT /invoices/{id}` keeps the stored value whatever the body says. Every invoice that existed before migration `0006_invoice_direction` is `issued`. An unknown value is rejected as a malformed body / invalid query.

`status` is `PENDIENTE` (every new invoice, and every invoice that existed before migration `0003_invoice_status`), `PAGADA` or `ANULADA`. The request body of create/update has no status: create starts `PENDIENTE`, update keeps the current one. Only `PUT /invoices/{id}/status` changes it, and any status may follow any other.

Currency codes are 3 to 4 letters (`USDT` is supported). `exchange_rate_source` (optional in the request, `null` in the response when absent) is one of `bcv`, `frankfurter`, `binance_p2p`: the source of the suggested quote the rate came from (pairs with USDT come from Binance P2P: only `USDT/VES` and `VES/USDT`). Any other value is `422 invoice.exchange_rate_invalid`; it is stored as `null` when the note needs no rate. The rate keeps full precision; amounts round to 2 decimals.

`exchange_rate` is the number of invoice-currency units worth 1 unit of the rate currency: `1 USD = 40.00 VES` above. `total_in_rate_currency = total / exchange_rate`. Databases created before migration `0002_invert_exchange_rate` stored the inverse; that migration inverts every stored rate so converted totals do not change.

Request body (`InvoiceInput`): `direction` (optional), `invoice_number`, `date`, `client_id`, `notes`, `currency_code`, `currency_symbol`, `exchange_rate`, `exchange_rate_source?`, `rate_currency_code`, `rate_currency_symbol`, `amounts_in?` (`invoice` default, or `base`), `items: [{ description, quantity, unit_price, base_unit_price? }]`, `taxes: [{ tax_id | null, key?, name, rate }]`, `withholdings` (see Withholdings). Any other `amounts_in` is a malformed body.

| Method | Path | Response |
| --- | --- | --- |
| GET | `/invoices?direction=&number=&client_document=&date_from=&date_to=` | `200 [Invoice]` of that `direction` (`issued` default, or `received`) ordered by date desc, id desc. Empty parameters are ignored |
| GET | `/invoices/next-number` | `200 { "invoice_number": "000008" }`. Issued invoices only: received numbers are typed by the user and never suggested |
| GET | `/invoices/last-rate?currency_code=VES&rate_currency_code=USD&direction=` | Scoped by `direction` (`issued` default). `200 { "exchange_rate": 40.0 }` or `{ "exchange_rate": null }` |
| GET | `/invoices/{id}` | `200 Invoice` |
| GET | `/invoices/{id}/pdf` | `200 application/pdf` download (`Content-Disposition: attachment; filename="factura-000001.pdf"`, `invoice-…` in English). Readers allowed. Titled "Recibo de pago" ("Payment receipt" in English); a received invoice is titled "Factura recibida" ("Received invoice"), shows the supplier (client row) in the header block labelled "PROVEEDOR" ("SUPPLIER") and the account settings in the second block labelled "FACTURADO A" ("BILLED TO") instead of "FACTURAR A" ("BILL TO") and downloads as `factura-recibida-<number>.pdf` (`received-invoice-<number>.pdf`). Layout: issuer header, bill-to and currency blocks, items table that continues on new pages, totals with the rate-currency equivalent, notes and page footers. Labels and number formats follow the account `locale` |
| POST | `/invoices` | `201 Invoice` |
| PUT | `/invoices/{id}` | `200 Invoice` (items and taxes are replaced) |
| PUT | `/invoices/{id}/status` | Body `{ "status": "PAGADA" }`. `200 Invoice`. Owner or full grantee (`403 access.read_only` for readers); a value other than the three exact strings: `422 invoice.status_invalid` |
| POST | `/invoices/export` | Body `{ "invoice_ids": [1, 2], "direction": "issued", "local_timestamp": "2026-11-20T15:30:00" }` (`direction` optional, default `issued`: every id must be an invoice of that direction, otherwise `404 invoice.not_found`; `local_timestamp` optional: the client's wall clock, names the files; absent = server UTC). Queues an export and returns `202 Export` at once (see Exports). Readers allowed. Duplicate ids count once; empty list: `422 invoice.export_empty`; more than 500 ids: `422 invoice.export_too_many` (param `max`); any id outside the account: `404 invoice.not_found`; bad `local_timestamp`: `422 export.timestamp_invalid`. While an export of the same ids and direction by the same user is still `processing`, the same export is returned instead of queueing another |
| DELETE | `/invoices/{id}` | `204` (deletes items, taxes, attachments and their stored files) |

Export archive layout, ids in request order. Names inside the archive follow the account `locale` (`es` shown first, `en` second); `facturador` is the product name and is not translated:

```text
facturador-20261120T153000.xlsx                 matrix: sheets Facturas, Conceptos, Impuestos (Invoices, Line items, Taxes)
000001_20-11-2026_Empresa-anonima/              en: 000001_11-20-2026_Empresa-anonima/
  000001_20-11-2026_Empresa-anonima_recibo.pdf  en: …_receipt.pdf (same document as GET /invoices/{id}/pdf)
  000001_20-11-2026_Empresa-anonima_adjunto-1_Comprobante-pago.png    en: …_attachment-1_Comprobante-pago.png
```

Folder names are `<number>_<date>_<client name>` (`dd-mm-yyyy` in Spanish, `mm-dd-yyyy` in English), each part reduced to ASCII letters, digits and `-` (accents folded, spaces and `/ \ | + & _ -` become one `-`, other punctuation dropped, at most 60 characters); a client without a usable name becomes `cliente-<id>` / `client-<id>`. A repeated folder name gets `-2`, `-3`… Received exports (`direction: "received"`) keep the same structure with these names: archive and workbook `facturador-pagar-<ts>` (es) / `facturador-payables-<ts>` (en), counterparty column "Proveedor" / "Supplier", folder `<number>_<date>_<supplier name>` with `proveedor-<id>` / `supplier-<id>` for an unnamed supplier, and PDF suffix `_factura.pdf` / `_invoice.pdf`. The stored `file_name` already carries the received prefix. Attachments keep their upload order and original extension; one whose stored file is missing is left out.

Filter rules: `number` matches as a substring; `client_document` is normalized (uppercase, `-`, ` ` and `.` removed) and matched as a substring of the normalized client document; `date_from` / `date_to` are inclusive and must be valid dates (422); `date_from` after `date_to`: 422.

Numbering rule (`next-number`): take every invoice number of the account that ends in digits, pick the one with the highest numeric value, keep its prefix and zero padding and add one (`000007` → `000008`, `F0009` → `F0010`). No invoices: `000001`.

Save rules (ported from `desktop/src/services/invoice_service.rs::prepare`), in this order:

1. Trim number and notes. Number required (422 `invoice.number_required`), for both directions.
2. Date must be a valid `YYYY-MM-DD` (422).
3. `client_id` must be a client of the same account (422).
4. Currency code trimmed and uppercased, required (422); empty symbol becomes the code.
5. Rate currency code trimmed and uppercased, required (422); empty symbol becomes the code.
6. When currency and rate currency are equal (case-insensitive) the rate is forced to `1`. The rate must be finite and > 0 (422).
7. Every tax needs a non-empty name and a finite rate within 0..=100 (422).
8. Items without description are dropped; descriptions are trimmed. At least one item (422). Quantity finite and > 0 (422). Unit price finite and >= 0 (422).
   - `amounts_in = base` (the note's item prices are fixed in the base currency, `rate_currency_code`; `invoice` is the default and what every note before migration `0040_invoice_amounts_in` is): every item needs a finite `base_unit_price` >= 0 (a missing one is 422 `invoice.base_price_required`, a negative or non-finite one 422 `invoice.unit_price_invalid`) and the server sets `unit_price = round(base_unit_price * exchange_rate, 2)`, ignoring any `unit_price` sent. Currency and rate currency must differ (case-insensitive), otherwise 422 `invoice.base_currency_same`. Update recomputes from the `base_unit_price` sent, never from a converted price. With `invoice`, `base_unit_price` is dropped (`null` in the response) and `unit_price` is taken as sent. Recurring generation with base amounts stores `amounts_in = base` and the template price as `base_unit_price`; totals, PDF and exports use the converted `unit_price`.
   - `attach_pdf` (boolean, optional; migration `0041_attach_pdf`): whether the note PDF goes in its email besides the attachments marked `send_by_email`. A missing value is `true` on create and KEEPS the stored value on update (older clients that do not know the field must not reset it); the response always carries it. With `false`, the email carries only the flagged attachments (the size cap is unchanged). With `false` and no flagged attachment there is nothing to send: `POST /accounts/{id}/invoices/{id}/email` answers 422 `invoice.email_nothing_to_send` before claiming or sending, and nothing is recorded as sent or failed. Recurring templates (`/recurring-invoices`) take and return the same `attach_pdf` (default `true` when missing; stored column, `true` for every template that existed before) and the notes they generate inherit it. An automatic send with nothing to send is not an error: the run keeps `status = created` and the invoice, its `email_status` is `skipped` and its `error` is `nothing_to_send` (the template stays active).
9. Number unique inside the account for `issued`; for `received` unique per account and supplier (`client_id`), and the two directions never clash (409 `invoice.number_duplicated`).

### Exports

Exports are processed in the background (see `POST /invoices/export`). Each export belongs to the user who requested it: other users of the account, the owner included, get `404 export.not_found`. Every route needs read access to the account.

`Export`:

```json
{
  "id": 7, "direction": "issued", "status": "processing", "file_name": "facturador-20261121T153000.zip",
  "invoice_count": 2, "size_bytes": null, "created_at": "2026-11-21T19:30:00Z",
  "finished_at": null, "expires_at": null, "error_code": null
}
```

`status` is `processing` (queued or being written), `finished`, `failed` or `expired`. `size_bytes` and `finished_at` are set when it finishes. A finished export is downloadable for 48 hours: `expires_at = finished_at + 48 h` (set for `finished` and `expired`, otherwise `null`). After that a background sweep (every minute) deletes the file from disk and the export stays listed as `expired`. `error_code` tells why it failed: `export.invoices_missing` (every selected invoice was deleted before processing), `export.archive_too_large` (over 4 GiB or 65 535 files), `export.attempts_exhausted` or `internal.unexpected` (after 3 attempts).

| Method | Path | Response |
| --- | --- | --- |
| GET | `/exports` | `200 [Export]` of the current user, newest first |
| GET | `/exports/{id}` | `200 Export` |
| GET | `/exports/{id}/download` | `200 application/zip` streamed from disk, with `Content-Disposition: attachment; filename="<file_name>"` and `Content-Length`. `409 export.not_ready` while processing; `409 export.failed` when failed; `410 export.expired` once its 48 hours are over |
| DELETE | `/exports/{id}` | `204`. Removes the export and its file (any status, `expired` included); an export still processing is cancelled |

### Attachments

`Attachment`: `{ "id": 1, "invoice_id": 1, "file_name": "receipt.pdf", "content_type": "application/pdf", "size_bytes": 1234, "created_at": "..." }`

| Method | Path | Body | Response |
| --- | --- | --- | --- |
| GET | `/invoices/{id}/attachments` | | `200 [Attachment]` ordered by id |
| POST | `/invoices/{id}/attachments` | `multipart/form-data`, one or more parts named `file` | `201 [Attachment]` |
| GET | `/invoices/{id}/attachments/{attachment_id}` | | `200` raw bytes with `Content-Type`, `X-Content-Type-Options: nosniff` and `Content-Disposition: attachment; filename="..."`; non-ASCII names add `filename*=UTF-8''...` (RFC 5987) next to an ASCII fallback, and clients must prefer `filename*` |
| DELETE | `/invoices/{id}/attachments/{attachment_id}` | | `204` |

Rules: each file at most `MAX_UPLOAD_BYTES` (413 otherwise); the original file name is kept for display and download only, stored files use generated names; an upload with no `file` part: 400.

## Tax unit (U.T.)

Global registry of the Venezuelan Unidad Tributaria value in bolivares, with history by date, so the ISLR subtrahend can use the U.T. in force on a document's issue date. SENIAT publishes no API: an admin enters each value by hand. Not account-scoped. Migration `0035_tax_units` seeds Bs 9 from 2023-01-01 (the start date is approximate; an admin can correct it by deleting the row and entering it again) and Bs 43 from 2025-06-02 (Gaceta Oficial 43.140, Providencia SNAT/2025/000048).

`TaxUnit`: `{ "id": 2, "valid_from": "2025-06-02", "value": 43.0, "gazette_ref": "Gaceta Oficial 43.140, Providencia SNAT/2025/000048", "source": "seed", "created_at": "2026-01-01T00:00:00Z" }`. `source` is `seed` for the migration rows and `manual` for entries created through the API.

| Method | Path | Notes |
|---|---|---|
| GET | `/tax-units` | Any signed-in user. `200 [TaxUnit]`, newest `valid_from` first |
| GET | `/tax-units/on/{date}` | Any signed-in user. `{date}` is `YYYY-MM-DD`. `200 TaxUnit`: the entry with the greatest `valid_from` not after the date. 422 `tax_unit.date_invalid` for a malformed date. 422 `tax_unit.unavailable` when the date is earlier than the first entry (never a value of 0) |
| POST | `/tax-units` | Admin only (403 `access.admin_required`). Body `{ "valid_from": "2026-03-01", "value": 60.0, "gazette_ref": "optional" }`. `201 TaxUnit` with `source: "manual"`. 422 `tax_unit.value_invalid` unless `value` is finite and > 0. 422 `tax_unit.gazette_too_long` over 200 characters (a blank one is stored as null). 409 `tax_unit.date_duplicated` when an entry already starts on `valid_from` |
| DELETE | `/tax-units/{id}` | Admin only. `204`; 404 `tax_unit.not_found`. Entries are never edited: to correct one, delete it and enter it again. A later phase snapshots the value into each document, so deleting an entry never changes an issued document |

## Binance account sync (USDT)

A Binance account is a pseudo bank: bank code `9901` ("Binance", not a SUDEBAN code) on a bank account whose `currency_code` is `USDT`. It reuses the bank-sync endpoints (`GET .../sync/providers` offers provider `binance` with the write-only fields `apiKey` and `apiSecret`, both kind `secret`; `PUT/GET .../sync`, `POST .../sync/enable|disable`, runs, the admin cycle trigger). Differences:

- `PUT .../sync` body: `apiKey` (alias `api_key`) and `apiSecret` (alias `api_secret`) replace `username` and `password` (the same JSON fields also work); a blank or omitted one keeps the stored value. `security_answers` and `account_suffix` are ignored. The account must be in USDT (422 `bank_sync.field_invalid`, field `currency`).
- The key is checked before anything is stored (`GET /sapi/v1/account/apiRestrictions`): 422 `bank_sync.binance_key_not_read_only` (param `detail` lists the permissions to disable: `enableWithdrawals`, `enableInternalTransfer`, `permitsUniversalTransfer`, `enableSpotAndMarginTrading`, `enableMargin`, `enableFutures`); 422 `bank_sync.binance_key_invalid` (401 or Binance code -2014 / -2015); 503 `bank_sync.binance_unavailable`.
- `GET .../sync` returns `api_key_set` and `password_set` (the secret) and an empty `username`; neither is ever returned.
- Runs are read in-process (no worker, no Redis job) but go through the same dispatcher, so the automation still needs `REDIS_URL` and `BANK_SYNC_PAYLOAD_KEY`. Each attempt re-checks the key is read-only; a rejected or no longer read-only key fails the run as `LOGIN_REJECTED` and turns the sync off. API outages are `BANK_UNAVAILABLE` (retried), unreadable responses `PARSE_FAILED`.
- Imported statements have format `BINANCE_API` (not an upload format) with no balance column.

## System mail (administration)

The server's own outgoing mail (email verification and 2FA codes, account notices, and the invoice fallback when an account has no enabled sender) is configured by an administrator (`AdminUser`: pure admin or `admin_granted`), not by `SMTP_*` variables.

| Method | Path | Body | Response |
| --- | --- | --- | --- |
| GET | `/admin/mail/settings` | | `200 { configured, host, port, tls, username, from_email, from_name, enabled, password_set, updated_at, updated_by }`. `configured: false` (defaults, `enabled: false`) until settings exist. The password is never returned. |
| PUT | `/admin/mail/settings` | `{ host, port, tls: starttls\|tls\|none, username, password?, clear_password?, from_email, from_name, enabled }` | `200` same shape as GET. An empty or absent `password` keeps the stored one; `clear_password: true` removes it; a new `host` or `username` without a new `password` is `422 smtp.password_required`. Takes effect at once (no restart). |
| POST | `/admin/mail/test` | `{ to, settings? }` | `204`. `settings` (same shape as the PUT body, not saved) are tried; without them the saved ones are used (enabled or not; none saved: `422 smtp.not_configured`). `503 smtp.test_failed` carries the password-free reason. `429 auth.rate_limited` (5 per 10 minutes per admin). |

Errors reuse the sender ones: `422 smtp.host_required`, `smtp.port_invalid`, `smtp.tls_invalid`, `smtp.from_invalid`, `smtp.host_not_allowed` (internal hosts unless `SMTP_ALLOW_PRIVATE_HOSTS`), `smtp.secret_key_missing` (no `MFA_ENCRYPTION_KEY` to seal a password), `403 access.admin_required`. While the settings are missing or disabled, mail-dependent endpoints answer `503 mfa.email_unavailable` and invoice sending without an account sender `smtp.not_configured`.

Startup: when `system_mail_settings` is empty and `SMTP_HOST` is set, the `SMTP_*` values are stored once (password sealed; skipped with an error log without `MFA_ENCRYPTION_KEY`). Afterwards `SMTP_*` are ignored with a warning at every startup. `SMTP_ALLOW_PRIVATE_HOSTS` stays an environment variable.

## Backend configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | required | PostgreSQL connection string |
| `JWT_SECRET` | required | HMAC secret for tokens (at least 32 bytes) |
| `JWT_TTL_MINUTES` | `720` | Token lifetime |
| `BIND_ADDRESS` | `0.0.0.0:8080` | Listen address |
| `CORS_ALLOWED_ORIGINS` | `http://localhost:8081` | Comma-separated origins allowed by CORS |
| `ATTACHMENTS_DIR` | `./storage/attachments` | Where uploaded files are stored |
| `MAX_UPLOAD_BYTES` | `10485760` | Per-file upload limit |
| `DEFAULT_LOCALE` | `es` | Fallback language |
| `SMTP_HOST`, `SMTP_PORT`, `SMTP_USERNAME`, `SMTP_PASSWORD`, `SMTP_FROM`, `SMTP_TLS` | deprecated | Seed the system mail settings once while the table is empty; see System mail |
| `ADMIN_USERNAME`, `ADMIN_PASSWORD`, `ADMIN_DISPLAY_NAME` | removed | Ignored with a warning; the first admin is created through `/setup` |
| `BINANCE_API_URL` | `https://api.binance.com` | Base URL of the Binance REST API used by Binance account sync |
