# Web client (`web/`)

Vanilla single-page app (HTML, CSS, JavaScript ES modules) for the multi-user invoicing system. No framework, no build step, no dependencies: any static server can serve `web/` as is, with `index.html` as the entry point. Every request follows `docs/comments/api-contract.md`.

The source files carry no comments (S8). This document holds everything a reader needs that the code alone does not say.

## Quick path

1. Serve the folder: `python3 -m http.server 8081 -d web` (in production, the static service of `docker-compose.yml` on port 8081).
2. Run the backend on the same host, port 8080. The client calls `${location.protocol}//${location.hostname}:8080/api/v1`.
3. Open `http://localhost:8081`, sign in, and pick a language on the login form.
4. Run the tests: `cd web && node --test tests/` (Node 22 or later, no install step).

## Structure

Hexagonal layout (S9). Dependencies only point inward: `ui` → `application` → `domain`; `infrastructure` implements the ports; `main.js` wires everything.

| Folder | Role | Depends on |
|--------|------|------------|
| `js/domain/` | Pure rules: money rounding, invoice totals, display totals, CSV rows, client search, pagination, months, invoice drafts, local timestamps, export polling decision, errors | nothing (only key constants for error messages) |
| `js/application/` | Use cases: session, account context, invoices and attachments, exports, clients, taxes, settings, sharing, users. `ports.js` lists the methods every port must provide | domain, ports passed in |
| `js/infrastructure/` | Adapters: `http-client.js` (fetch, headers, error envelope), `http-api.js` (one method per contract endpoint), `web-storage.js` (sessionStorage / localStorage), `locale-loader.js` | constants, domain errors |
| `js/i18n/` | `t()` with fallback, key constants (`keys.js`), `Intl` formatters, `data-i18n` resolver | constants |
| `js/ui/` | DOM only: router, components, views, app orchestration | application through `ctx`, domain for pure calculations |
| `js/constants/` | Every named literal (S10): routes, API paths, storage keys, events, roles, permissions, themes, locales, currencies, document types, HTTP vocabulary | nothing |
| `js/config.js` | The only place that derives the API base URL. Change `API_PORT` or `API_PREFIX` there | nothing |
| `js/main.js` | Composition root: builds adapters, checks they implement the ports (`assertImplements`), creates use cases, starts the app | everything |
| `locales/` | `es.json` (default) and `en.json`, nested keys, same key set | — |
| `css/` | `app.css` (themes and layout), `print.css` (loaded with `media="print"`) | — |
| `img/` | Theme and lock icons, used as CSS masks so they follow the text color | — |
| `tests/` | `node --test` suites. Not linked from the app | — |

### Ports

JavaScript has no interfaces, so ports are method lists in `application/ports.js`. `main.js` fails fast when an adapter lacks one; a test does the same check for the HTTP adapter.

| Port | Methods |
|------|---------|
| auth | `login`, `me` |
| users | `listUsers`, `createUser` |
| accounts | `listAccounts` |
| grants | `listGrants`, `createGrant`, `revokeGrant` |
| settings | `getSettings`, `saveSettings` |
| clients | `listClients`, `createClient`, `updateClient`, `deleteClient` |
| taxes | `listTaxes`, `createTax`, `updateTax`, `deleteTax` |
| invoices | `listInvoices`, `getInvoice`, `nextNumber`, `lastRate`, `createInvoice`, `updateInvoice`, `deleteInvoice`, `downloadInvoicePdf`, `setInvoiceStatus`, `exportInvoices` |
| attachments | `listAttachments`, `uploadAttachments`, `downloadAttachment`, `deleteAttachment` |
| exports | `listExports`, `getExport`, `downloadExport`, `deleteExport` |
| sessionStore | `load`, `save`, `clear` |
| preferences | `getTheme`, `setTheme`, `getLocale`, `setLocale` |

Account-scoped methods take the account id first; use cases read it from the account context, so views never build paths.

## Screens and routes

Hash routing (`#/path`), so any static server works without rewrite rules.

| Route | Screen | Who |
|-------|--------|-----|
| `#/login` | Username, password, language | anyone |
| `#/dashboard` | Month indicators, total billed, last 6 months bars, latest invoices, CSV export of every invoice | signed in |
| `#/invoices?number=&client_document=&date_from=&date_to=` | Explicit filters (kept in the hash), sums, pages of 25, status badge, row selection and queued ZIP export ("Exportar") of the selected invoices | signed in |
| `#/exports` | "Exportaciones" / "Exports": the caller's ZIP exports of the selected account with status, download and delete; refreshes itself while one is processing | signed in (readers too) |
| `#/invoices/new`, `#/invoices/:id/edit` | Editor with live preview | owner of the selected account |
| `#/invoices/:id` | Read-only sheet, status badge (status selector for the owner), PDF download, attachments | signed in |
| `#/clients` | Search (name, document, email, city), document type filter, invoice count, CRUD, link to the client's invoices | signed in; CRUD for owner |
| `#/taxes` | CRUD (name, rate, active, default) | signed in; CRUD for owner |
| `#/settings` | Account currency (presets or custom), theme, language, issuer data | signed in; saving for owner |
| `#/sharing` | Readers of my account (grant by username, revoke with confirmation) and accounts shared with me | signed in |
| `#/users` | List and create users | role `admin` only |
| `/tax-units` (Unidad tributaria, in More > Administration) | Current U.T. value and its dated history (valid from, Bs value, gazette, source). Admins add a value (date, value, optional gazette) and delete a row with a confirmation; others get no controls (`canManageTaxUnits`). `TaxUnitService.taxUnitOn(date)` resolves the value for a document date (used by later previews) | signed in; add and delete for `admin` |

Unknown routes go to the dashboard (or login). Write routes on a read-only account and admin routes for non-admins redirect to the dashboard.

## Decisions

### Sessions and accounts

| Topic | Decision |
|-------|----------|
| Token | Stored with `expires_at` and the user under `facturas.session` in `sessionStorage`, so closing the tab signs out. An expired stored session is dropped on load |
| 401 | Any 401 on a request that carried a token clears the session, the selected account and the settings cache, returns to `#/login` and shows the server message. A 401 on login (no token yet) only shows the message on the form |
| Account switcher | `GET /accounts` fills the switcher: own account first, then shared ones labeled "(read-only)". The selection survives reloads in `facturas.account` (`sessionStorage`). Switching asks before discarding unsaved editor changes and then opens the dashboard |
| Read-only (S5) | Three layers: the shell shows a banner "Read-only: account shared by X"; views hide every create / edit / delete control and disable settings inputs; the use cases throw `ReadOnlyAccountError` before calling the API (tested). The server still answers 403 if anything slips through |
| Sharing (S5, S6) | Grants always act on the caller's own account (`/me/grants`), whatever account is selected. Revoking asks for confirmation |
| Users (S3) | The Users tab appears only for `admin`; the use case also refuses non-admins before calling the API |

### Money rules

| Topic | Decision |
|-------|----------|
| Rounding | `roundMoney` rounds half away from zero to cents, like Rust's `f64::round`. Every line and every tax is rounded before it is added, exactly as `desktop/src/models/invoice.rs` and the backend |
| Totals | Items without a description are left out of the preview, as the backend drops them on save. Non-numeric inputs count as zero in the preview and are rejected (`ValidationError`) before saving |
| Display totals | `displayTotals` ports `DisplayTotals`: an invoice joins the converted sum only when it is issued in the account currency or its rate is expressed in it; the rest is summed apart per currency and shown as "Not converted: …". Used by the dashboard, the invoice sums and the CSV display column |
| Display currency | Always the selected account's `currency_code`, so an accountant sees the owner's figures as the owner does |
| CSV | Same 17 columns and order as `desktop/src/services/export_service.rs`: one row per item (one row for an invoice without items), UTF-8 with BOM, CRLF, amounts with two decimals and a dot. Headers are translated; the 16th is "Total in {code}" and stays empty when the total is not known exactly |

### Invoice editor

| Topic | Decision |
|-------|----------|
| Defaults | New invoices take the suggested number from `next-number`, today's date, the account currency as both invoice and rate currency (rate 1) and every active default tax preselected |
| Taxes on saved invoices | The invoice's copied taxes come first and stay checked even if the catalog changed; active catalog taxes not applied are offered unchecked |
| Withholding on one tax | Each document tax line has a local `key` (`t1`, `t2`..., the first free one); a withholding with base `tax` stores `base_tax_key` and its amount is `max(round(tax_line_amount x rate / 100) - subtrahend, 0)`. Ticking a catalog withholding of that base looks for the document line whose `tax_id` equals the catalog `base_tax_id`; without it (or with a null id, tax deleted) nothing is applied and the editor says why. Removing a tax line also removes the withholdings that depend on it and shows a toast. The catalog form offers "On a specific tax" with a select of the account's taxes |
| Subtrahend from the U.T. | A catalog withholding has `subtrahend_kind` (`none` / `fixed` / `tax_unit_factor`, a missing one is inferred) and `subtrahend_factor` (default 83.3334, finite and > 0). For `tax_unit_factor` a line computes `round(U.T. x rate / 100 x factor)` in VES from its `taxUnitValue` (`effectiveSubtrahend`, same formula as the server). The editor card fetches the U.T. of the issue date with `taxUnitService.taxUnitOn` (cached per date, `TaxUnitResolver`); a loaded document keeps its stored `tax_unit_value` while its date is unchanged, drafts and date changes re-resolve. A 422 `tax_unit.unavailable` shows a warning in the card and leaves no subtrahend; saving surfaces the server error. The recurring template form does not preview (the server resolves the U.T. on each run). The card and the sheet show `Sustraendo: U.T. 43,00 x 3 % x 83,3334 = 107,50`. Fixed and none lines compute as before |
| Exchange rate | Entered as invoice-currency units per 1 rate-currency unit (`1 USD = 36.50 VES`); the hint names both currencies. Disabled and forced to 1 while the invoice and rate currencies match. Choosing another currency asks `last-rate` and fills the suggestion when one exists. Comma or dot decimals are acceptedCurrency codes are 3 to 4 letters (`USDT` is a preset, symbol `USDT`); a USDT note works like a USD one. A suggested rate sends `exchange_rate_source` (`BCV` to `bcv`, `Frankfurter (ECB)` to `frankfurter`, `Binance P2P` to `binance_p2p`); a typed or edited rate sends null, and the sheet shows `1 USDT = 1.084,50 VES (Binance P2P)` when the note has a source |
| Items | Enter in a description moves to the next row and creates it at the end. Removing the last row leaves an empty one |
| Attachments | Files picked on an unsaved invoice wait in a list and are uploaded right after the first save. A saved invoice uploads immediately (multipart, one `file` part per file). Downloads use the server file name when `Content-Disposition` is readable, otherwise the stored `file_name` |
| Unsaved changes | A router guard asks before leaving the route, switching account or logging out; `beforeunload` covers closing the tab. Ctrl+S (or Cmd+S) saves |
| Language change | Changing the language re-renders the current route. The editor keeps its draft, dirty flag and pending files in the per-route `ctx.viewState`, so nothing is lost |
| Narrow screens | Below 1100 px the form and the preview alternate with the Edit / Preview toggle |

### PDF download

"Descargar" / "Download" on the detail screen fetches `GET /invoices/{id}/pdf` as a blob and saves it with the server file name (`factura-000001.pdf`); there is no print dialog. The PDF is rendered by the backend, so web and desktop share one layout. `print.css` still keeps a browser print (Ctrl+P) limited to `.sheet`.

### Invoice status and export request

| Topic | Decision |
|-------|----------|
| Status | `status` is `PENDIENTE`, `PAGADA` or `ANULADA` (`constants/invoice-statuses.js`); a missing or unknown value reads as `PENDIENTE` (`domain/invoice-status.js`). Badges: pending warning, paid success, void danger. The owner changes it from a selector on the detail screen (`PUT /invoices/{id}/status`); read-only accounts only see the badge |
| Selection | First column of the Invoices table: a master checkbox in the header and one per row, each with an `aria-label`. The master covers every invoice of the current results, across pages, and shows indeterminate when only some are selected. The selection survives page changes; new filters re-render the view and reset it. Pure rules live in `domain/selection.js` |
| Export | "Exportar" / "Export" (the dashboard keeps its CSV export). With nothing selected `exports.request` throws `NoInvoiceSelectedError` before any request and the view shows "No has seleccionado ninguna factura." as an error toast. Otherwise it posts `{"invoice_ids": [...], "local_timestamp": "YYYY-MM-DDTHH:MM:SS"}` to `/invoices/export` (the browser wall clock from `domain/timestamp.js`, so the server names the files in the user's local time), disables the button while waiting, receives `202` and the queued `Export`, and shows "Estamos procesando su reporte" / "We are processing your report" with a "Ver exportaciones" link to `#/exports`. Nothing is downloaded at this point |

### Exports section

| Topic | Decision |
|-------|----------|
| Use cases | `application/exports.js`: `request`, `list`, `get`, `download`, `remove`. None goes through the read-only guard: the backend scopes exports to the requesting user, so readers of a shared account manage their own exports too |
| List | `GET /exports`, shown in server order (newest first): file name, request date (`created_at` with the locale date-time format), invoice count, size (`B` / `KiB` / `MiB` with the locale number format, `—` while unknown), "Disponible hasta" / "Available until" (`expires_at` with the locale date-time format, `—` when `null`; `ui/export-status.js#availableUntilText`), status badge and actions. Empty list: "Aún no hay exportaciones." / "There are no exports yet." |
| Status | `constants/export-statuses.js`; `ui/export-status.js` maps `processing` → "Procesando" (info), `finished` → "Finalizado" (success), `failed` → "Fallido" (danger), `expired` → "Expirado" / "Expired" (neutral: the 48 h availability ended and the server deleted the file); any other value is shown raw in a neutral badge |
| Actions | "Descargar" only for `finished`: `GET /exports/{id}/download` as a blob saved with the server `Content-Disposition` name (fallback: `file_name`). "Eliminar" for any status, after a confirmation dialog: `DELETE /exports/{id}` (`204`), then the list is reloaded. Server errors such as `export.not_ready` or `export.not_found` arrive already localized through `Accept-Language` and are shown as toasts. An `expired` export offers only "Eliminar". If it expires while the list is open, the download answers `410 export.expired` (`domain/exports.js#isExpiredDownloadError`): the localized message is shown as a toast and the list is reloaded, so the row turns "Expirado" |
| Polling | `ui/exports-poller.js` chains one `setTimeout` of 3 s (`EXPORTS_POLL_MILLISECONDS`) at a time while `domain/exports.js#shouldPoll` finds a `processing` export, and stops when none is left. The router has no teardown hook, so each tick first checks that the view node is still in the document (`isConnected`); leaving the route, switching account or changing language detaches it and ends the chain without a request. Only `processing` triggers polling (`expired` never does). A failed refresh shows one error toast per outage and keeps retrying on the same 3 s cadence while the view is mounted; further failures stay silent until a refresh succeeds, which ends the outage (the next failure toasts again) |

### Internationalization (S11)

| Topic | Decision |
|-------|----------|
| Catalogs | `locales/es.json` (neutral professional Spanish, default and fallback) and `locales/en.json`, loaded with `fetch` at start |
| Lookup | `t(key, params)` resolves dotted keys in the active locale, then in Spanish, then returns the key itself. `{name}` placeholders are replaced; unknown placeholders stay visible |
| Keys | Code never writes a key string: `i18n/keys.js` builds frozen constants (`K.invoices.title` → `"invoices.title"`) with `defineKeys`. A test fails when a constant is missing in a catalog, a catalog key has no constant, a `K.…` reference in the source does not resolve, or the two catalogs differ |
| Static HTML | `index.html` has no text: elements carry `data-i18n` (also `data-i18n-aria-label`, `data-i18n-placeholder`) and are filled at runtime |
| Formats | `Intl.NumberFormat` and `Intl.DateTimeFormat` with `es-VE` or `en-US`, grouping always on (`1.234,56` / `1,234.56`). `YYYY-MM-DD` dates are formatted in UTC so they never shift a day |
| API messages | Every request sends `Accept-Language` with the active locale; server error messages are shown as-is. Client-side messages (network failure, non-JSON error, read-only, not admin, invalid number) come from the catalogs |
| Document types | Stored values stay as in the desktop data (`RIF`, `Cédula`, `NIT`, `Pasaporte`); the label is translated through `documentTypes.<value>`, falling back to the raw value for unknown types |

### Binance account sync

Bank `9901` ("Binance") is in the known bank list; picking it in the bank account form sets the currency to `USDT` (leaving it turns `USDT` back to `VES`). The sync form is driven by the provider fields the API offers: `apiKey` and `apiSecret` render as password inputs. The draft keeps the key in `username` and the secret in `password`, so the request sends the canonical names and leaves blank ones out (the server keeps the stored value); `api_key_set` and `password_set` drive the "saved" placeholders. A short help text asks for a read-only key. Errors `bank_sync.binance_key_not_read_only` (with the permissions to disable), `binance_key_invalid` and `binance_unavailable` show inline, and the run failure `bank_sync.run.binance_key_rejected` (`BINANCE_KEY_REJECTED`) shows in the history like the other codes.

### Theme and language preferences

The browser keeps the last theme and language in `localStorage` (`facturas.theme`, `facturas.locale`), so the login screen already uses them. The theme toggle also saves the theme in the own account settings in the background. On a browser with no saved theme, the own account theme is adopted after login. Saving Settings on the own account applies its theme and language at once; settings of a shared account are never applied to the viewer's interface.

### No magic strings (S10): what counts

| Named constant | Left inline on purpose |
|----------------|------------------------|
| Routes and hash prefix, API paths and query parameter names, storage keys, DOM event names, keyboard keys, roles, permissions, themes, locale codes and Intl tags, i18n keys, HTTP methods, headers and statuses, currencies, document types, page size, chart months, toast duration | HTML tag names, CSS class names, input `type` values, ARIA attribute names, `Intl` option values, and contract field names (`currency_code`, `issuer_name`, …) used as object properties. They are markup or schema vocabulary, not values that could drift between modules |

### Security notes

All dynamic text goes through `textContent` or `createTextNode` (the `h()` helper never uses `innerHTML`), so client names, notes or server messages cannot inject markup. Blobs are downloaded through short-lived object URLs.

## Tests

`cd web && node --test tests/` runs `tests/index.js`, which imports every `*.test.js` file in the folder (Node 24 does not accept a directory argument by itself).

| File | Covers |
|------|--------|
| `invoice-totals.test.js` | Ported cases from `desktop/src/models/invoice.rs`: taxes on subtotal, conversion, `total_in`, printed lines adding up, positive zero, half-away rounding, dropped empty items, non-numeric inputs |
| `display-totals.test.js` | Ported `DisplayTotals` cases, including code case and list rounding |
| `invoice-selection.test.js` | Select one, select all across pages, deselect all, indeterminate state, ids outside the results |
| `invoice-export.test.js` | Export local timestamp (`YYYY-MM-DDTHH:MM:SS`) and zero padding, status strings, unknown status as pending |
| `exports.test.js` | Export status strings, verbatim processing / status / empty texts in both languages, status label and badge mapping (unknown shown raw), `shouldPoll`, size text (also unchanged for attachments), poller: 3 s chain, stop when nothing processes, no double timer, stop when unmounted, retry after an error with one toast per outage, stop retrying when unmounted or stopped; `expired` label and neutral badge, not downloadable, not polled; "Disponible hasta" text and `—` for `null`; `export.expired` recognition |
| `page-components.test.js` | `table()` headers with a minimal fake DOM: text labels and `num` class kept, node labels and extra classes |
| `helpers.test.js` | CSV columns, quoting, BOM and empty-items row; client search; pagination; months; decimal parsing; drafts from scratch and from saved invoices |
| `i18n.test.js` | Interpolation, fallback to Spanish, missing keys, unknown locales, change listeners, `defineKeys` |
| `http-client.test.js` | Fake `fetch`: `Accept-Language` and `Authorization` headers, JSON body, empty query values, 204, error envelope, 401 with and without session, non-JSON and network errors, file name from `Content-Disposition`, contract paths and multipart upload, status `PUT`, export `POST` with `local_timestamp` returning the queued `Export` and its errors, export list / read / blob download / `204` delete paths, `409` and `410 export.expired` download errors, port completeness |
| `use-cases.test.js` | Fake ports: read-only accounts reject every write before the API, reads still work, create vs update routing, grants trim and require the username, admin-only users, session login / logout / expiry, status changes owner-only, export blocked without a selection, export request with the local clock, readers can request, list, read, download and delete their exports |
| `locales.test.js` | Key parity between `es` and `en`, constants vs catalogs, every `K.…` reference, every `data-i18n` key, no empty translation |

## Known limitations

- The API host is derived from the page host with a fixed port (8080). Serving the web client and the API behind one reverse proxy needs a change in `js/config.js` only.
- Reading the download file name from `Content-Disposition` across origins requires the backend to list it in `Access-Control-Expose-Headers`; without it the client falls back to the stored `file_name` (attachments and exports).
- Lists are loaded whole and paged on the client (the contract has no server pagination).
- Out of scope by A4: password change, user deactivation, admin access to other users' data.

## Cobrar / Pagar in `web-svelte/` (issued and received invoices)

The SvelteKit client (`web-svelte/`) separates receivables (`direction: "issued"`, menu Cobrar) from payables (`"received"`, menu Pagar). The same components serve both; the direction is a parameter, never a second copy of a view.

| Topic | Decision |
|-------|----------|
| Navigation | Inicio, group Cobrar (list `/invoices`, "Crear factura"), group Pagar (list `/payables`, "Registrar factura"), then Exportaciones, Clientes, Impuestos, Compartir, Configuración. `/invoices` keeps its address so existing links work |
| Editor | `/editor` is issued; `/editor?direction=received` opens a received draft. Editing a saved invoice follows its stored direction (immutable). Received: the number is typed (required, nothing suggested, `next-number` is not called), the counterparty reads "Proveedor", pending reads "Por pagar" (`status.to_pay`) |
| Requests | The `direction` parameter or body field is sent only for `received`; the server defaults to `issued`, so issued requests are byte-identical to before. Applies to the list, `last-rate` and the export request; create always writes `direction` |
| Amounts in (notes) | The note editor replaces the single "Divisa" select with the recurring form's block (`ui/views/parts/CurrencyAmountsFields.svelte`, shared): `amountsIn` `invoice` (default; legacy responses read as it) or `base`, plus the note-currency and base/reference selects. Shared rules live in `domain/amounts-in.ts` (re-exported by `recurring.ts`). In `base` each line enters `baseUnitPrice` (rate currency) and shows `round(base x rate)`; totals use the converted prices (`pricedInvoice`). Switching base to invoice keeps the converted prices as unit prices; invoice to base seeds `unit_price / rate` (2 decimals, empty without a rate). Base with equal currencies is blocked client-side (`editor.err_base_same`), as is a missing base price (`editor.err_base_price`); the server codes `invoice.base_currency_same` / `invoice.base_price_required` map to the same messages. The detail sheet shows "Montos fijados en {base}" and each line's base price |
| Lists | One filter/results/selection state follows `store.listDirection`; entering the other list starts its filters over. The export button sends the direction of the list on screen |
| Dashboard | Cards per direction (month amount, month count, total, pending = status `PENDIENTE`), net balance = total receivable minus total payable (both converted to the account currency; amounts without a rate stay per currency in each card note), 6-month chart with both series, latest invoices of both directions with a type column, one CSV export per direction. Balances are computed client-side from the per-direction lists (there is no balances endpoint) |
| CSV | Same columns for both; the counterparty header is `csv.supplier` ("Proveedor" / "Supplier") for received |
| Exports view | A column shows the direction of each export |
| i18n | Literal keys only, direction mapped with explicit ternaries/maps. New keys live in `lib/i18n/locales/{es,en}.json`; desktop's catalogs are synced in a later phase |
