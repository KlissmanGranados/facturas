# Desktop client (`desktop/`): design notes

The desktop app is an egui client of the REST API in `docs/comments/api-contract.md`. It keeps no local database: every read and write goes through HTTP with a bearer token held in memory. Source files carry no comments (rule S8); this document holds the knowledge they used to carry, organized by module.

## Quick map

| Layer | Folder | Owns |
|-------|--------|------|
| Composition root | `src/main.rs` | Builds `HttpApi` and `LocalFiles`, wires every service, reads `FACTURAS_API_URL` |
| Domain | `src/domain/` | Models, money rules, formatting, locale and theme codes. No I/O |
| Application | `src/application/` | Ports (traits), use-case services, `Session`, `AppError` |
| Infrastructure | `src/infrastructure/` | HTTP adapter (`http/`), CSV/HTML export, local files and the system opener |
| i18n | `src/i18n/`, `locales/*.json` | `t` / `t_with`, key constants, embedded catalogs |
| UI | `src/ui/` | egui shell, views, widgets, theme |

Dependency direction: `ui` → `application` → `domain`; `infrastructure` implements `application::ports`. Only `main.rs` knows concrete adapters.

## Domain (`src/domain`)

### Money and totals (`mod.rs`, `invoice.rs`, `invoice_item.rs`, `tax.rs`)

- `round_money(x) = round(x * 100) / 100`. Every printed line (item subtotal, each tax amount) is rounded before it is added, so the printed lines always add up to the printed total. The backend applies the same rule.
- `Invoice::subtotal` folds from `+0.0`: `Sum` over an empty `f64` iterator yields `-0.0`, which prints as `-0.00`.
- Taxes are percentages (`16.0` means 16 %) computed on the invoice subtotal.
- `InvoiceTax` is a snapshot of a catalog tax (name and rate copied when applied), so editing, deactivating or deleting the catalog tax never alters issued invoices. `tax_id` may be `None` once the catalog tax is gone.
- `Tax::is_default`: pre-selected on new invoices. Inactive taxes stay for history but are not offered on new invoices; the server stores an inactive tax with `is_default = false`.
- Withholding on one tax: `WithholdingBase::Tax` (wire `tax`). The catalog `Withholding` carries `base_tax_id` (a catalog tax); the document `InvoiceWithholding` carries `base_tax_key`, the document-local `key` (`t1`, `t2`...) of one of its `InvoiceTax` lines. Amount = `round_money(max(round_money(tax_line_amount) * rate / 100 - subtrahend_converted, 0))`, the same order of operations as the backend; the tax line is found by key, never by catalog id or position. A key that matches no line withholds 0 and `Invoice::withholdings_missing_tax` blocks saving (same pattern as an unconvertible subtrahend). `push_tax` gives a new tax line the first free `t<n>`; `Withholding::to_invoice_withholding(taxes)` maps `base_tax_id` to the key of the document line with that `tax_id` and returns `BaseTaxMissing` when there is none (a catalog withholding without its tax cannot be applied: the editor shows it disabled with a message, and default withholdings that cannot be applied are skipped on a new document). Responses from older servers parse: a missing `key` is empty, a missing `base_tax_key` is `None`; an empty key is not sent, so the server assigns it. `Invoice::remove_tax_line` (used by the editor on untick or remove) also drops every withholding whose `base_tax_key` is that line's key, so a freed key can never rebind a withholding to another tax; the editor shows a toast naming the dropped withholdings. The rate is the plain 0-100 percentage the user types.
- ISLR subtrahend from the tax unit: `SubtrahendKind { None, Fixed, TaxUnitFactor }` (wire `none|fixed|tax_unit_factor`) plus `subtrahend_factor` (default `DEFAULT_TAX_UNIT_FACTOR` 83.3334, `valid_factor`: finite and > 0; the catalog form blocks saving otherwise). The document `InvoiceWithholding` also carries `tax_unit_value`. For `TaxUnitFactor`, `effective_subtrahend` is `round_money(U.T. * rate / 100 * factor)` in VES (`subtrahend_currency()`/`subtrahend_symbol()` are VES/Bs whatever the stored fields say), so the preview matches the server, which stays authoritative on save; without a U.T. nothing is subtracted. `Fixed` and `None` compute exactly as before. Responses of an older server without `subtrahend_kind` parse as `Fixed` when they carry an amount, else `None`. Requests send the kind always, the factor only for `TaxUnitFactor` and the amount fields only for the other kinds. `InvoicePort::tax_unit_on(date)` (`GET /tax-units/on/{date}`; any failure, including 422 `tax_unit.unavailable`, is `None`) feeds `InvoiceService::tax_unit_for` -> `TaxUnitFill`. The editor resolves it synchronously like the rate suggestion, only when a tax unit withholding is applied or the issue date changes (`EditorState::tax_unit_lookup_due`/`apply_tax_unit_fill`); unavailable shows a warning. A loaded document keeps its stored `tax_unit_value` until its date changes. Where withholdings are listed (editor card and totals, document sheet) the line `Sustraendo: U.T. 43,00 × 3 % × 83,3334 = 107,50` is shown (`labels::subtrahend_formula`).
- `billable_items`: rows without a description are dropped and descriptions are trimmed. The editor preview uses it too, so the preview shows exactly what will be saved.

### Currencies and exchange rate (`invoice.rs`, `currency.rs`, `settings.rs`)

- `exchange_rate` is units of `currency_code` per one unit of `rate_currency_code` (`1.0` when both are the same currency); the editor row reads `1 <rate currency> = <rate> <note currency>`.
- USDT is a preset currency (symbol `USDT`, name key `currency.usdt`). Currency codes are 3 to 4 ASCII letters: the only desktop validation is `BankAccount::validate` (`CURRENCY_CODE_LENGTHS`); the invoice editor only offers presets. USDT follows the same rate direction as USD (`1 USDT = 40,00 VES`; a VES note referenced to USDT totals in USDT by dividing by the rate).
- `Invoice.exchange_rate_source` is the wire code (`bcv`, `frankfurter`, `binance_p2p`) of the suggestion the rate came from; the response's `null` or missing field reads as `None`. `domain::rate_source_code` maps the suggestion's display name (`BCV`, `Frankfurter (ECB)`, `Binance P2P`) to it; an unknown name sends nothing. `EditorState::sync_rate_source` runs before saving: the shown suggestion's source, the stored one while rate and currencies are untouched, none for a manual rate (the field is omitted from the request). The document sheet shows `Fuente de la tasa` under the rate (`sheet.rate_source`, `rate_source.*`).
- Amounts in (`Invoice.amounts_in: AmountsIn`, wire `invoice|base`, a missing value reads as `invoice`; `InvoiceItem.base_unit_price: Option<f64>`). In `base` mode the user types each line's base price (the base currency is `rate_currency_code`) and `unit_price = round_money(base * exchange_rate)`, the same as the server; `Invoice::reprice_from_base` is applied every frame to the editor items, in `editor_document` (totals and preview) and in `InvoiceService::save`, so the totals always use converted prices. `Invoice::set_amounts_in`: base to invoice keeps the converted prices and drops the base ones; invoice to base seeds `base = round_money(unit / rate)` when the rate is positive. `Invoice::base_currency_conflict` (base with equal currencies) disables Save with `editor.base_currency_same` and `InvoiceService::save` refuses it with `AppError::BaseCurrencySame` before any request (the server answers `invoice.base_currency_same`). Requests always send `amounts_in` and send `base_unit_price` only in base mode. `attach_pdf` is never sent: the backend keeps the stored value when it is absent. The editor replaces the single "Divisa" select with the radio `editor.amounts_in`, the note currency picker and a second picker (`editor.base_currency` in base mode, `editor.reference_currency` otherwise) that edits `rate_currency_code`; either change asks for the rate of the new pair.
- `rate_currency_code` is a snapshot of the configured currency when the invoice was created. Changing the configured currency never alters existing invoices.
- `total_in(code)` is known only when the invoice is issued in `code` or its rate is expressed in `code`. Nothing is converted with a guessed rate.
- `DisplayTotals::of` sums what is expressible in the display currency and keeps the rest apart, one entry per currency code (uppercased, sorted). The UI shows those leftovers with codes, not symbols, because several currencies share `$`.
- `PRESET_CURRENCIES` holds `(code, symbol)`; the display names live in the locale files (`currency.*`) and are mapped in `ui/labels.rs`.

### Other domain values

- `client.rs`: document types (`RIF`, `Cédula`, `NIT`, `Pasaporte`) are stored data values shared with existing invoices and the backend, so they stay as constants. The UI shows a translated label for each (`ui/labels.rs`).
- `locale.rs`: `es` (default, A2) and `en`. `parse_or_default` falls back to Spanish.
- `settings.rs`: theme codes `dark` / `light`; unknown values fall back to dark.
- `account.rs`: roles `admin` / `user`; permissions `owner` / `read`. An unknown permission is treated as `read` (least privilege).
- `format.rs`: presentation formats stay as in the original app (`1.234,56`, `16 %`, rates with up to 4 decimals, `DD/MM/YYYY`). Month names moved to the locale files. `file_size(bytes, locale)` is the one locale-aware number: binary units (`B`, `KB`, `MB`, `GB`, 1 KB = 1024 B, symbols not translated), one decimal trimmed when zero, `1,5 MB` / `1.234 GB` in Spanish and `1.5 MB` / `1,234 GB` in English. `display_timestamp_in(value, zone)` shows an RFC 3339 server timestamp as `DD/MM/YYYY HH:MM` in a time zone (`display_local_timestamp` uses the computer's zone); unparseable values are shown as received.
- `export.rs`: `Export` and `ExportStatus` (`Processing`/`Finished`/`Failed`/`Expired`, wire `processing`/`finished`/`failed`/`expired`). An unknown or missing status reads as `Failed`, so the row is never offered for download nor polled forever, and can still be deleted. `Expired` is a finished export whose file the server deleted 48 h after `finished_at`: listed, never downloadable, not polled, still deletable. `Export::expires_at` (optional RFC 3339 UTC; set by the server for finished and expired exports) is when the file stops being downloadable. `is_downloadable` is true only for `Finished`. `ERROR_EXPIRED` (`export.expired`) is the `410` code of downloading an export that expired in the meantime. `ReloadOutage` is the pure decision of which failed list reloads get an error toast: `failed(user_initiated)` returns true for the first failure of an outage and for every reload the user asked for, false for later automatic ones; `succeeded()` ends the outage. Polling is pure: `should_poll(list)` is true while any export is processing, and `next_reload_in(list, since_last_reload)` returns `None` when nothing is processing, otherwise the time left until `POLL_INTERVAL` (3 s) has passed (zero when due).

## Application (`src/application`)

### Ports (`ports.rs`)

One trait per capability: `ConnectionPort` (server URL, token, language), `AuthPort`, `UserPort`, `AccountPort` (accounts and grants), `ClientPort`, `TaxPort`, `InvoicePort`, `AttachmentPort`, `SettingsPort`, `DocumentPort` (CSV, save files, open files). Account resources take the account id explicitly. `InvoicePort` also changes the payment status (`update_invoice_status`). `ExportPort` covers the queued ZIP exports: `request_export`, `list_exports`, `get_export`, `download_export` (bytes of a finished export) and `delete_export`.

### Session and authentication (`session.rs`)

| Rule | Where |
|------|-------|
| Login sets server and language first, then stores the token only after success | `AuthService::login` |
| A failure while loading accounts or settings after login drops the token again | `AuthService::login` |
| Any `401` drops the token; the UI then ends the session and shows "session expired" on the login screen | `AuthService::expire_on_unauthorized`, `FacturadorApp::fail` |
| The own account is always present and first; the active account survives an accounts refresh, otherwise it falls back to the own account | `Session::set_accounts` |
| UI language: login selector before login, the own account `locale` after login | `effective_locale` |

Theme and language always come from the user's own account settings. Opening a shared account changes the data, currency and issuer shown, never the reader's language or theme. The theme toggle always saves the own account settings.

### Read-only gating (`services.rs`)

Every write use case (`create`, `update`, `delete`, `save`, invoice `set_status`, settings `save`) calls `ensure_writable` first and returns `AppError::ReadOnly` without contacting the server when the active account permission is `read`. The UI additionally hides or disables the controls (create buttons, edit/delete actions, editor, quick client creation, attachment upload/delete, settings form). The server still enforces the same rule with `403`.

### Invoice save and attachments (`InvoiceService`)

1. Drop blank item rows; force the rate to `1` when both currencies are equal.
2. `POST` (new) or `PUT` (existing) the invoice; the server validates and returns the stored invoice.
3. Upload the files picked in the editor (`multipart/form-data`, one part named `file` per file).
4. Delete the stored attachments removed in the editor.

Steps 3 and 4 report failures in `SaveOutcome::problems` without losing the saved invoice. Files picked in the editor stay as local paths (`EditorState::pending_files`) until the invoice is saved, so cancelling never uploads anything.

Opening an attachment downloads its bytes and hands them to `DocumentPort::open_bytes`.

### Payment status (`InvoiceService`) and ZIP exports (`ExportService`)

- `Invoice::status` is `InvoiceStatus` (`Pending`/`Paid`/`Void`, wire values `PENDIENTE`/`PAGADA`/`ANULADA`). A missing or unknown value from the server reads as `Pending`. The invoice request body never carries `status`; `set_status` uses `PUT /accounts/{id}/invoices/{invoice}/status` and the UI updates every loaded copy (list, results, detail, open editor snapshot) with the returned value.
- Exports are asynchronous on the server. `ExportService::request(account, ids, local_time)` returns `AppError::NothingSelected` for an empty selection without calling the server (the UI shows it as a toast: "No has seleccionado ninguna factura."). Otherwise it `POST`s `{"invoice_ids": [...], "local_timestamp": "YYYY-MM-DDTHH:MM:SS"}` (the local wall clock, `LOCAL_TIMESTAMP_FORMAT`, used by the server to name the files) to `/accounts/{id}/invoices/export`, which answers `202` with the queued `Export`; the UI then shows "Estamos procesando su reporte" / "We are processing your report". No save dialog is shown at request time.
- `all`, `get`, `save` (download then `DocumentPort::save_file`; a failed download writes nothing) and `delete` work for every user with access to the account, readers included: an export belongs to the user who requested it, not to the account, so there is no `ensure_writable` here. The server answers `404` for another user's export, `409 export.not_ready` / `export.failed` for a download that is not possible and `410 export.expired` when its file was already deleted; those messages come localized and are shown as-is. `AppError::has_code(code)` matches a server error code.
- The download is buffered in memory (the HTTP adapter reads the body, then the file is written). Streaming the body straight to disk would need a writer-based port and cleanup of partial files; the server side is already streamed.
- Row selection lives in `ui/selection.rs` (`Selection`): ids kept in result order, master state `None`/`Partial`/`All`. A new search (filters changed) resets it; a reload of the same search keeps the ids still present.

### Cobrar / Pagar (invoice direction)

`InvoiceDirection` (`issued` = Cobrar, `received` = Pagar) lives in `domain/invoice.rs`; `Invoice.direction` and `Export.direction` read it from the wire (missing means issued) and `InvoiceFilter.direction` picks the list. Requests of the issued flow are unchanged: `direction` is only sent when it is `received` (query of the list and last-rate, create body, export body). `next-number` is never requested for received invoices (`InvoiceService::next_invoice_number` answers an empty string) and saving a received invoice without a number fails locally with `AppError::NumberRequired`. The dashboard balances are pure functions in `domain/invoice.rs` (`DirectionSummary`, `net_balance` = total receivable minus total payable, `monthly_totals`). In the UI the top bar has two groups (Cobrar, Pagar) with the list and the create action of each direction; the list, filters, editor, detail sheet, exports table and CSV header (`csv.supplier`) follow the direction, and a pending received invoice reads "Por pagar" (`status.to_pay`).

The invoice sheet (`ui/document.rs`, `sheet_parties`) inverts the parties for received invoices like the server PDF: the supplier heads the sheet (`sheet.supplier`), the account is billed (`sheet.billed_to`) and the title is `sheet.title_received`. The dashboard's recent list mixes both directions with a type column. The desktop and web catalogs are byte-identical (`cmp` them after any change); `keys.rs` defines every catalog key, even ones only the web uses.

### Errors (`error.rs`)

`AppError::Server` and `AppError::Unauthorized` carry `error.message` from the contract envelope; the UI shows it as-is. Client-side errors (`Transport`, `ReadOnly`, `NoSession`, `NothingSelected`, `UnexpectedResponse`, `LocalFile`) map to i18n keys through `message_key`.

## Infrastructure (`src/infrastructure`)

### HTTP adapter (`http/`)

- `routes.rs` holds every path, query parameter and header prefix as constants. The server URL typed at login is normalized: trailing `/` removed and `/api/v1` appended unless already present.
- Every request sends `Accept-Language` with the active locale and, once logged in, `Authorization: Bearer <token>`.
- Error mapping (`map_error`): `401` → `Unauthorized` (message optional); a body with the contract envelope → `Server { status, code, message }`; anything else → `UnexpectedResponse { status }`. Connection failures → `Transport`.
- DTOs (`dto.rs`) are the only serde types; request bodies omit `id` and computed fields as the contract requires. Responses tolerate extra fields (`client_name`, totals, `attachment_count`): totals are recomputed locally with the same domain rules.
- `reqwest` 0.13 is used in blocking mode with `json`, `multipart`, `query` and `rustls`. In 0.13 the TLS feature is named `rustls` (not `rustls-tls`) and `RequestBuilder::query` needs the `query` feature. Calls are synchronous like the original SQLite calls.
- Tests (`http/tests.rs`) run a tiny `TcpListener` server per test that records method, target, headers and body and answers with `Connection: close` (so reqwest never reuses a connection the fake will not read again). It also decodes chunked bodies.

### Local files (`files.rs`, `export.rs`)

| Output | Location |
|--------|----------|
| Invoice PDF | Rendered by the backend (`GET /invoices/{id}/pdf`) and saved where the user picks in a save dialog, suggested as `<pdf prefix>-<number>.pdf` (`factura-000001.pdf`) |
| Invoices ZIP export | Queued with `POST /invoices/export`, built by the backend, downloaded from the Exports view (`GET /exports/{id}/download`) and saved where the user picks, suggested as the export `file_name` from the server |
| Downloaded attachment | `<system temp>/facturador/attachments/<attachment id>_<safe name>`, opened with the system application |

- File names are sanitized (`[A-Za-z0-9.-]`, leading dots removed), so a server-provided name can never escape the cache folder.
- System opener: `xdg-open` on Linux, `open` on macOS, `cmd /C start ""` on Windows.
- CSV (dashboard export only) is UTF-8 with BOM so Excel keeps accents. Invoices without items still produce one row. The "total in display currency" column stays empty when it is not known exactly. Headers come from the locale files.
- `exchange_rate` is invoice-currency units per 1 rate-currency unit (`1 USD = 36.50 VES`); `total_in_rate_currency` divides by it.

## i18n (`src/i18n`, `locales/`)

- `locales/es.json` and `locales/en.json` are flat `key → text` maps embedded with `include_str!`. Placeholders use `{name}` and are filled by `t_with(key, &[(P_NAME, value)])`.
- `keys.rs` defines every key through the `define_keys!` macro, which also produces `ALL` (test-only) so a test can prove both catalogs have exactly the same keys and that every constant has a text. Placeholder names are separate `P_*` constants.
- The active locale is thread-local: egui runs on one thread, and each test thread gets its own locale, so tests that switch language never interfere.
- A missing key renders as the key itself (visible, never a crash); the parity test keeps that from shipping.
- Server messages are localized by the server through `Accept-Language`; the client never translates them.

## UI (`src/ui`)

### Shell (`app.rs`)

- Without a session the app shows the login view; with a session, the top navigation, the account bar and the active view.
- The account bar holds the account switcher (`GET /accounts`), the read-only indicator ("shared by X"), the user name with its role and the sign-out button. It turns amber while a shared account is open.
- Switching account or signing out with unsaved editor changes asks to discard them first.
- Only one interactive modal at a time; confirmations stay on top.
- Toast expiry is resolved on the next frame (stored as `NaN` until the clock is known).
- `next-number` is fetched on every reload of a writable account; the untouched new draft follows it.
- The "Users" tab exists only for `admin`; "Sharing" exists for everyone and always works on the caller's own account (`/me/grants`).
- "Exports" exists for everyone (read-only accounts too) and works on the active account. `ExportsState` keeps the list and `loaded_at`; entering the view, switching account (state reset) or requesting an export (`loaded_at = None`) forces a load the next time it is drawn. While any export is processing, the view asks egui for a repaint with `request_repaint_after(next_reload_in(...))` and reloads when it is due; when nothing is processing it stops. There are no background threads: the reload is a blocking call like every other request. `loaded_at` is set even when a load fails, so a failing server is retried every 3 s at most, not every frame. `ExportsState::outage` (`ReloadOutage`) keeps those retries quiet: the timed reloads (`reload_exports(false)`) toast only the first failure of an outage, while loads the user asked for (`load_exports`: entering the view, "Refresh", after a delete or a download) always report; a successful reload ends the outage. A suppressed failure still goes through `fail`, so an expired session still signs the user out. The list shows an "Available until" column (`expires_at` in local time with the request-date format, `—` when absent) and a muted badge with a tooltip for expired exports.
- "Download" first re-reads the export (`GET /exports/{id}`) so a deleted or no longer finished export refreshes the list instead of opening a save dialog; the dialog suggests the export `file_name`. If the download itself answers `410 export.expired` (the sweep ran between the check and the download), the server message is shown and the list is reloaded. "Delete" asks for confirmation (`ConfirmAction::DeleteExport`) and reloads the list afterwards, also when it failed (for example, already deleted elsewhere).

### Layout gotchas (egui 0.32)

- Editor two-pane threshold `TWO_PANE_MIN_WIDTH = 1164`: each pane must fit an item row: 2 × (card chrome 52 + fixed columns 358 + minimum description 160) + gap 24. The item row needs at least 518 px of inner width.
- A vertical-only `ScrollArea` does not clip horizontally: the editor form keeps 10 px clear of the scrollbar (`set_width(available - 10)`).
- `ui.columns` splits the exact width available this frame (scrollbar included), which a wrapping row with precomputed widths cannot guarantee; dashboard cards and the notes/attachments pair use it.
- Pressing outside a focused widget defocuses it. Enter in an item description is detected as `lost_focus && Enter`, then focus jumps to the next row (created when needed).
- Top navigation: the panel separator is darker than the theme border and a frame stroke would leave an unpainted 1 px gap, so the hairline is painted inside the panel.
- Inside right-to-left `Sides` the primary action is added first so it ends up rightmost; the segmented control reverses its options in right-to-left layouts.
- Invoice sheet (`document.rs`): `columns` lay out justified and would stretch wrapped text, so each column gets a plain top-down layout. Strong text uses the widget foreground color, not `override_text_color`, so the sheet overrides both to keep paper colors in both themes. Inner width = width − 2 × margin − 2 × 1 px stroke.
- `badge` is painted at its own size, so it never stretches to a table row height.
- `right_cell` right-aligns amounts so they line up by the last digit (egui has no tabular figures).
- `text_field`: `TextEdit` adds a 2 × 10 px margin, so the desired width is `width − 20`. The date field reserves margin 20 + spacing 4 + calendar button 34 + slack.
- Buttons placed next to labeled fields add a spacer of one body line plus item spacing so they align with the inputs.
- Calendar state lives in egui memory per field id, so date fields never share a picker.
- Chart value labels are clamped inside the chart for the first and last bars.

### Theme (`theme.rs`)

Design tokens only: neutral canvas, surfaces with hairline borders, moderate radii, one blue accent. Views never use raw colors. The invoice sheet is paper colored in both themes. Focused inputs get an accent outline. Scrollbars float with a soft handle that darkens on hover (handle opacities only apply to floating bars).

### No magic strings

| Kind | Where |
|------|-------|
| Env var, default URL, window sizes | `main.rs` |
| API paths, query names, multipart field, bearer prefix | `infrastructure/http/routes.rs` |
| Cache dirs, PDF/ZIP extensions, opener commands | `infrastructure/files.rs` |
| Export status wire values, poll interval, local timestamp format | `domain/export.rs`, `application/services.rs` |
| Roles, permissions, themes, locales, document types, currency defaults, date formats | `domain/*` |
| i18n keys and placeholder names | `i18n/keys.rs` |
| egui widget ids | `ui/ids.rs` |
| Icons and the empty-cell dash | `ui/icons.rs` |

Remaining literals are format templates without words, sample formats used as hints (`J-12345678-9`, `0414-0000000`, `USD`, `$`) and test fixtures.

## Tests

| Area | File |
|------|------|
| Money, totals, display totals, formatting (file sizes per locale, local timestamps), payment status values | `domain/invoice.rs`, `domain/format.rs` |
| Export status values (expired, unknown reads as failed), downloadable rule, polling decision and timing, one error toast per reload outage | `domain/export.rs` |
| Read-only gating, save/upload/delete orchestration, status change, export request (empty selection never calls the server, local timestamp sent), readers list/download/delete exports, failed download saves nothing, attachment opening, error pass-through | `application/services.rs` (fakes in `application/fakes.rs`) |
| Login, token drop on `401`, locale selection, account switching | `application/session.rs` |
| Paths, headers, JSON mapping (status default), error envelope, multipart, download, status `PUT`, export `POST` (`202` + `Export`), exports list/get/download/`DELETE` (`204`), `409` and `410 export.expired` envelopes | `infrastructure/http/tests.rs`, `infrastructure/http/routes.rs` |
| `Export` JSON (all fields, `expires_at` present/null/missing, `expired`, missing/null/unknown values), export request body | `infrastructure/http/dto.rs` |
| CSV in both languages, safe cache, PDF names | `infrastructure/export.rs`, `infrastructure/files.rs` |
| Locale key parity, placeholders, month names, labels (export statuses and messages in es/en), "Available until" cell | `i18n/mod.rs`, `ui/date_field.rs`, `ui/labels.rs`, `ui/views/exports.rs` |
| Row selection (toggle, select all, partial state, pruning) | `ui/selection.rs` |

Client validation of business rules (required fields, duplicates, ranges, numbering) now lives in the backend; the desktop tests cover only what the desktop decides.
