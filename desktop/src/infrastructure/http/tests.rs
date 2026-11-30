use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use super::*;
use crate::application::ports::MfaChallenge;

#[derive(Debug)]
struct Recorded {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct Canned {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

fn json(status: u16, body: &str) -> Canned {
    Canned {
        status,
        content_type: "application/json",
        body: body.as_bytes().to_vec(),
    }
}

fn read_request(stream: &mut BufReader<std::net::TcpStream>) -> Recorded {
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        stream.read_line(&mut header).unwrap();
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.insert(name.trim().to_lowercase(), value.trim().to_string());
        }
    }
    let mut body = Vec::new();
    if let Some(length) = headers.get("content-length") {
        body.resize(length.parse().unwrap(), 0);
        stream.read_exact(&mut body).unwrap();
    } else if headers
        .get("transfer-encoding")
        .is_some_and(|v| v == "chunked")
    {
        loop {
            let mut size = String::new();
            stream.read_line(&mut size).unwrap();
            let size = usize::from_str_radix(size.trim(), 16).unwrap();
            let mut chunk = vec![0; size + 2];
            stream.read_exact(&mut chunk).unwrap();
            if size == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..size]);
        }
    }
    Recorded {
        method,
        target,
        headers,
        body,
    }
}

fn serve(responses: Vec<Canned>) -> (String, Receiver<Recorded>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (sender, receiver) = channel();
    thread::spawn(move || {
        for canned in responses {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let recorded = read_request(&mut reader);
            sender.send(recorded).unwrap();
            let mut stream = reader.into_inner();
            let head = format!(
                "HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                canned.status,
                canned.content_type,
                canned.body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&canned.body).unwrap();
            stream.flush().unwrap();
        }
    });
    (address, receiver)
}

fn api(address: &str, token: Option<&str>, locale: Locale) -> HttpApi {
    let api = HttpApi::new().unwrap();
    api.set_server(address);
    api.set_token(token.map(str::to_string));
    api.set_locale(locale);
    api
}

#[test]
fn login_posts_credentials_with_language_and_no_token() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"token":"abc","expires_at":"2026-11-21T10:00:00Z","refresh_token":"r1","user":{"id":3,"username":"ana","display_name":"Ana","role":"admin","created_at":"2026-11-20T10:00:00Z"}}"#,
    )]);
    let api = api(&address, None, Locale::En);
    let LoginOutcome::Authenticated(result) = api.login("ana", "secret123").unwrap() else {
        panic!("expected a session");
    };
    assert_eq!(result.token, "abc");
    assert_eq!(result.refresh_token, "r1");
    assert_eq!(result.user.id, 3);
    assert!(result.user.is_admin());
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/auth/login");
    assert_eq!(
        request.headers.get("accept-language").map(String::as_str),
        Some("en")
    );
    assert!(!request.headers.contains_key("authorization"));
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body["username"], "ana");
    assert_eq!(body["password"], "secret123");
}

#[test]
fn accounts_send_the_bearer_token_and_map_permissions() {
    let (address, requests) = serve(vec![json(
        200,
        r#"[{"owner":{"id":1,"username":"ana","display_name":"Ana"},"permission":"owner"},{"owner":{"id":2,"username":"luis","display_name":"Luis"},"permission":"read"}]"#,
    )]);
    let accounts = api(&address, Some("tok"), Locale::Es).accounts().unwrap();
    assert_eq!(accounts.len(), 2);
    assert!(accounts[0].is_writable());
    assert!(!accounts[1].is_writable());
    assert_eq!(accounts[1].owner.display_name, "Luis");
    let request = requests.recv().unwrap();
    assert_eq!(request.target, "/api/v1/accounts");
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer tok")
    );
    assert_eq!(
        request.headers.get("accept-language").map(String::as_str),
        Some("es")
    );
}

#[test]
fn invoice_search_sends_only_non_empty_filters_and_maps_the_invoice() {
    let (address, requests) = serve(vec![json(
        200,
        r#"[{"id":1,"invoice_number":"000001","date":"2026-11-20","client_id":4,"client_name":"Acme","client_document_type":"RIF","client_document_number":"J-123","notes":"","currency_code":"USD","currency_symbol":"$","exchange_rate":0.025,"rate_currency_code":"VES","rate_currency_symbol":"Bs","items":[{"id":1,"description":"Service","quantity":2.0,"unit_price":50.0,"subtotal":100.0}],"taxes":[{"id":1,"tax_id":1,"name":"IVA","rate":16.0,"amount":16.0}],"subtotal":100.0,"taxes_total":16.0,"total":116.0,"total_in_rate_currency":4640.0,"attachment_count":0}]"#,
    )]);
    let filter = InvoiceFilter {
        client_document: " J-1 ".into(),
        date_from: "2026-11-01".into(),
        ..InvoiceFilter::default()
    };
    let invoices = api(&address, Some("t"), Locale::Es)
        .search_invoices(9, &filter)
        .unwrap();
    let invoice = &invoices[0];
    assert_eq!(invoice.id, Some(1));
    assert_eq!(invoice.total(), 116.0);
    assert_eq!(invoice.total_in_rate_currency(), 4640.0);
    assert_eq!(invoice.taxes[0].tax_id, Some(1));
    assert_eq!(invoice.status, crate::domain::InvoiceStatus::Pending);
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(
        request.target,
        "/api/v1/accounts/9/invoices?client_document=J-1&date_from=2026-11-01"
    );
}

#[test]
fn create_invoice_sends_the_contract_body() {
    let (address, requests) = serve(vec![json(
        201,
        r#"{"id":5,"invoice_number":"F1","date":"2026-11-20","client_id":2,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","items":[],"taxes":[]}"#,
    )]);
    let invoice = Invoice {
        invoice_number: "F1".into(),
        date: "2026-11-20".into(),
        client_id: 2,
        items: vec![crate::domain::InvoiceItem {
            description: "x".into(),
            quantity: 1.0,
            unit_price: 3.0,
            ..crate::domain::InvoiceItem::new()
        }],
        taxes: vec![crate::domain::InvoiceTax {
            id: None,
            key: String::new(),
            tax_id: None,
            name: "IVA".into(),
            rate: 16.0,
        }],
        ..Invoice::new()
    };
    let saved = api(&address, Some("t"), Locale::Es)
        .create_invoice(9, &invoice)
        .unwrap();
    assert_eq!(saved.id, Some(5));
    let request = requests.recv().unwrap();
    assert_eq!(request.target, "/api/v1/accounts/9/invoices");
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert!(body.get("invoice_number").is_none(), "{body}");
    assert_eq!(body["fiscal"], true);
    assert_eq!(body["client_id"], 2);
    assert_eq!(body["items"][0]["unit_price"], 3.0);
    assert!(body["items"][0].get("id").is_none());
    assert!(body["taxes"][0]["tax_id"].is_null());
    assert!(body.get("id").is_none());
    assert!(body.get("status").is_none());
}

#[test]
fn next_number_preview_asks_for_the_chosen_sequence() {
    let (address, requests) = serve(vec![
        json(200, r#"{"invoice_number":"NF-000001"}"#),
        json(200, r#"{"invoice_number":"000043"}"#),
        json(200, r#"{"invoice_number":"000007"}"#),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let issued = InvoiceDirection::Issued;
    assert_eq!(
        client.next_invoice_number(9, issued, false).unwrap(),
        "NF-000001"
    );
    assert_eq!(
        client.next_invoice_number(9, issued, true).unwrap(),
        "000043"
    );
    assert_eq!(
        client
            .next_invoice_number(9, InvoiceDirection::Received, true)
            .unwrap(),
        "000007"
    );
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/9/invoices/next-number?direction=issued&fiscal=false"
    );
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/9/invoices/next-number?direction=issued&fiscal=true"
    );
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/9/invoices/next-number?direction=received"
    );
}

#[test]
fn invoice_maps_withholdings_and_older_servers_without_them() {
    use crate::domain::WithholdingBase;
    let (address, _requests) = serve(vec![json(
        200,
        r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","items":[{"description":"x","quantity":1,"unit_price":100}],"taxes":[{"tax_id":1,"name":"IVA","rate":16}],"withholdings":[{"id":7,"withholding_id":3,"name":"Ret IVA","rate":75,"base":"taxes","amount":12},{"name":"ISLR","rate":2,"base":"subtotal","amount":2}],"withholdings_total":14,"amount_due":102},{"id":2,"invoice_number":"2","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD"}]"#,
    )]);
    let invoices = api(&address, Some("t"), Locale::Es)
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap();
    let first = &invoices[0];
    assert_eq!(first.withholdings.len(), 2);
    assert_eq!(first.withholdings[0].withholding_id, Some(3));
    assert_eq!(first.withholdings[0].base, WithholdingBase::Taxes);
    assert_eq!(first.withholdings[1].withholding_id, None);
    assert_eq!(first.withholdings[1].base, WithholdingBase::Subtotal);
    assert_eq!(first.withholdings_total(), 14.0);
    assert_eq!(first.amount_due(), 102.0);
    assert!(invoices[1].withholdings.is_empty());
}

#[test]
fn create_invoice_sends_withholdings_in_the_body() {
    let (address, requests) = serve(vec![json(
        201,
        r#"{"id":5,"invoice_number":"F1","date":"2026-11-20","client_id":2,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD"}"#,
    )]);
    let invoice = Invoice {
        invoice_number: "F1".into(),
        client_id: 2,
        withholdings: vec![crate::domain::InvoiceWithholding {
            id: None,
            withholding_id: Some(3),
            name: "Ret IVA".into(),
            rate: 75.0,
            base: crate::domain::WithholdingBase::Taxes,
            base_tax_key: None,
            subtrahend: None,
            subtrahend_currency_code: String::new(),
            subtrahend_currency_symbol: String::new(),
            subtrahend_kind: crate::domain::SubtrahendKind::None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }],
        ..Invoice::new()
    };
    api(&address, Some("t"), Locale::Es)
        .create_invoice(9, &invoice)
        .unwrap();
    let request = requests.recv().unwrap();
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body["withholdings"][0]["withholding_id"], 3);
    assert_eq!(body["withholdings"][0]["name"], "Ret IVA");
    assert_eq!(body["withholdings"][0]["rate"], 75.0);
    assert_eq!(body["withholdings"][0]["base"], "taxes");
}

#[test]
fn withholding_catalog_uses_its_routes_and_body() {
    use crate::domain::{Withholding, WithholdingBase};
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":3,"name":"Ret IVA","rate":75,"base":"taxes","is_default":true,"active":true}]"#,
        ),
        json(
            201,
            r#"{"id":4,"name":"ISLR","rate":2,"base":"subtotal","is_default":false,"active":true}"#,
        ),
        json(
            200,
            r#"{"id":4,"name":"ISLR","rate":3,"base":"subtotal","is_default":false,"active":false}"#,
        ),
        json(204, ""),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let all = client.list_withholdings(9).unwrap();
    assert_eq!(all[0].base, WithholdingBase::Taxes);
    assert!(all[0].is_default);
    let mut w = Withholding {
        name: "ISLR".into(),
        rate: 2.0,
        ..Withholding::new()
    };
    let created = client.create_withholding(9, &w).unwrap();
    assert_eq!(created.id, Some(4));
    w.id = Some(4);
    w.rate = 3.0;
    w.active = false;
    client.update_withholding(9, &w).unwrap();
    client.delete_withholding(9, 4).unwrap();
    let list = requests.recv().unwrap();
    assert_eq!(
        (list.method.as_str(), list.target.as_str()),
        ("GET", "/api/v1/accounts/9/withholdings")
    );
    let create = requests.recv().unwrap();
    assert_eq!(create.method, "POST");
    let body: serde_json::Value = serde_json::from_slice(&create.body).unwrap();
    assert_eq!(body["base"], "subtotal");
    assert_eq!(body["is_default"], false);
    let update = requests.recv().unwrap();
    assert_eq!(
        (update.method.as_str(), update.target.as_str()),
        ("PUT", "/api/v1/accounts/9/withholdings/4")
    );
    let delete = requests.recv().unwrap();
    assert_eq!(
        (delete.method.as_str(), delete.target.as_str()),
        ("DELETE", "/api/v1/accounts/9/withholdings/4")
    );
}

#[test]
fn error_envelope_message_is_returned_as_is() {
    let (address, _requests) = serve(vec![json(
        409,
        r#"{"error":{"code":"client.has_invoices","message":"No se puede eliminar: el cliente tiene 2 factura(s)"}}"#,
    )]);
    let error = api(&address, Some("t"), Locale::Es)
        .delete_client(1, 4)
        .unwrap_err();
    assert_eq!(
        error,
        AppError::Server {
            status: 409,
            code: "client.has_invoices".into(),
            message: "No se puede eliminar: el cliente tiene 2 factura(s)".into(),
        }
    );
}

#[test]
fn unauthorized_maps_to_session_expiry() {
    let (address, _requests) = serve(vec![json(
        401,
        r#"{"error":{"code":"auth.token_expired","message":"Session expired"}}"#,
    )]);
    let error = api(&address, Some("old"), Locale::En)
        .list_taxes(1)
        .unwrap_err();
    assert_eq!(
        error,
        AppError::Unauthorized {
            message: "Session expired".into()
        }
    );
    assert_eq!(
        map_error(401, b"not json"),
        AppError::Unauthorized {
            message: String::new()
        }
    );
    assert_eq!(
        map_error(500, b"<html>"),
        AppError::UnexpectedResponse { status: 500 }
    );
}

#[test]
fn delete_accepts_no_content_and_revoke_uses_the_reader_path() {
    let (address, requests) = serve(vec![Canned {
        status: 204,
        content_type: "text/plain",
        body: Vec::new(),
    }]);
    api(&address, Some("t"), Locale::Es).revoke(8).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "DELETE");
    assert_eq!(request.target, "/api/v1/me/grants/8");
}

#[test]
fn settings_round_trip_maps_theme_and_locale() {
    let body = r#"{"currency_code":"VES","currency_symbol":"Bs","theme":"light","locale":"en","issuer_name":"Mi Negocio","issuer_document":"","issuer_address":"","issuer_phone":"","issuer_email":""}"#;
    let (address, requests) = serve(vec![json(200, body), json(200, body)]);
    let api = api(&address, Some("t"), Locale::Es);
    let settings = api.get_settings(3).unwrap();
    assert_eq!(settings.theme, crate::domain::ThemeMode::Light);
    assert_eq!(settings.locale, Locale::En);
    api.put_settings(3, &settings).unwrap();
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/3/settings"
    );
    let put = requests.recv().unwrap();
    assert_eq!(put.method, "PUT");
    let sent: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
    assert_eq!(sent["theme"], "light");
    assert_eq!(sent["locale"], "en");
    assert_eq!(sent["currency_code"], "VES");
}

#[test]
fn upload_sends_multipart_file_parts_and_download_returns_bytes() {
    let dir = std::env::temp_dir().join(format!("facturador-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("receipt.txt");
    std::fs::write(&file, b"hello").unwrap();
    let (address, requests) = serve(vec![
        json(
            201,
            r#"[{"id":7,"invoice_id":5,"file_name":"receipt.txt","content_type":"text/plain","size_bytes":5,"created_at":"2026-11-20T10:00:00Z"}]"#,
        ),
        Canned {
            status: 200,
            content_type: "application/octet-stream",
            body: b"hello".to_vec(),
        },
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let stored = api
        .upload_attachments(2, 5, std::slice::from_ref(&file))
        .unwrap();
    assert_eq!(stored[0].id, 7);
    let upload = requests.recv().unwrap();
    assert_eq!(upload.target, "/api/v1/accounts/2/invoices/5/attachments");
    assert!(
        upload
            .headers
            .get("content-type")
            .is_some_and(|v| v.starts_with("multipart/form-data"))
    );
    let text = String::from_utf8_lossy(&upload.body);
    assert!(text.contains("name=\"file\""), "{text}");
    assert!(text.contains("filename=\"receipt.txt\""), "{text}");
    assert!(text.contains("hello"));
    let bytes = api.download_attachment(2, 5, 7).unwrap();
    assert_eq!(bytes, b"hello");
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/2/invoices/5/attachments/7"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requests_without_server_fail_locally() {
    let api = HttpApi::new().unwrap();
    assert_eq!(api.accounts().unwrap_err(), AppError::NoSession);
}

#[test]
fn unreachable_server_is_a_transport_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let error = api(&address, None, Locale::Es).accounts().unwrap_err();
    assert!(matches!(error, AppError::Transport { .. }), "{error:?}");
}

#[test]
fn invoice_pdf_is_downloaded_from_the_pdf_route() {
    let (address, requests) = serve(vec![Canned {
        status: 200,
        content_type: "application/pdf",
        body: b"%PDF-1.4 x".to_vec(),
    }]);
    let api = api(&address, Some("t"), Locale::Es);
    let bytes = api.download_invoice_pdf(2, 5).unwrap();
    assert_eq!(bytes, b"%PDF-1.4 x");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.target, "/api/v1/accounts/2/invoices/5/pdf");
}

#[test]
fn invoice_status_is_read_from_the_wire_and_unknown_values_are_pending() {
    let (address, _requests) = serve(vec![json(
        200,
        r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","status":"PAGADA"},{"id":2,"invoice_number":"2","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","status":"ANULADA"},{"id":3,"invoice_number":"3","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","status":"ARCHIVADA"}]"#,
    )]);
    let invoices = api(&address, Some("t"), Locale::Es)
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap();
    let statuses: Vec<InvoiceStatus> = invoices.iter().map(|i| i.status).collect();
    assert_eq!(
        statuses,
        vec![
            InvoiceStatus::Paid,
            InvoiceStatus::Void,
            InvoiceStatus::Pending
        ]
    );
}

#[test]
fn status_change_puts_the_wire_value_and_returns_the_updated_invoice() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"id":5,"invoice_number":"000005","date":"2026-11-20","client_id":2,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","status":"PAGADA"}"#,
    )]);
    let invoice = api(&address, Some("t"), Locale::Es)
        .update_invoice_status(9, 5, InvoiceStatus::Paid)
        .unwrap();
    assert_eq!(invoice.id, Some(5));
    assert_eq!(invoice.status, InvoiceStatus::Paid);
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.target, "/api/v1/accounts/9/invoices/5/status");
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body, serde_json::json!({"status": "PAGADA"}));
}

const EXPORT_JSON: &str = r#"{"id":7,"status":"processing","file_name":"facturador-20261121T153000.zip","invoice_count":2,"size_bytes":null,"created_at":"2026-11-21T19:30:00Z","finished_at":null,"error_code":null}"#;

#[test]
fn export_request_posts_ids_and_local_time_and_parses_the_accepted_export() {
    let (address, requests) = serve(vec![json(202, EXPORT_JSON)]);
    let export = api(&address, Some("t"), Locale::En)
        .request_export(2, InvoiceDirection::Issued, &[3, 1], "2026-11-21T15:30:00")
        .unwrap();
    assert_eq!(export.id, 7);
    assert_eq!(export.status, crate::domain::ExportStatus::Processing);
    assert_eq!(export.file_name, "facturador-20261121T153000.zip");
    assert_eq!(export.invoice_count, 2);
    assert_eq!(export.size_bytes, None);
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/accounts/2/invoices/export");
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer t")
    );
    assert_eq!(
        request.headers.get("accept-language").map(String::as_str),
        Some("en")
    );
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({"invoice_ids": [3, 1], "local_timestamp": "2026-11-21T15:30:00"})
    );
}

#[test]
fn export_errors_keep_the_server_message() {
    let (address, _requests) = serve(vec![json(
        422,
        r#"{"error":{"code":"invoice.export_too_many","message":"Puedes exportar hasta 500 facturas a la vez."}}"#,
    )]);
    let error = api(&address, Some("t"), Locale::Es)
        .request_export(2, InvoiceDirection::Issued, &[1], "2026-11-21T15:30:00")
        .unwrap_err();
    assert_eq!(
        error,
        AppError::Server {
            status: 422,
            code: "invoice.export_too_many".into(),
            message: "Puedes exportar hasta 500 facturas a la vez.".into(),
        }
    );
}

#[test]
fn exports_are_listed_and_fetched_from_the_account() {
    let list = format!(
        r#"[{},{{"id":6,"status":"finished","file_name":"a.zip","invoice_count":1,"size_bytes":2048,"created_at":"2026-11-21T19:00:00Z","finished_at":"2026-11-21T19:00:02Z","error_code":null}}]"#,
        EXPORT_JSON
    );
    let (address, requests) = serve(vec![json(200, &list), json(200, EXPORT_JSON)]);
    let api = api(&address, Some("t"), Locale::Es);
    let exports = api.list_exports(2).unwrap();
    let ids: Vec<i64> = exports.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![7, 6]);
    assert_eq!(exports[1].size_bytes, Some(2048));
    assert_eq!(exports[1].status, crate::domain::ExportStatus::Finished);
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.target, "/api/v1/accounts/2/exports");
    assert_eq!(api.get_export(2, 7).unwrap().id, 7);
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.target, "/api/v1/accounts/2/exports/7");
}

#[test]
fn export_download_returns_the_zip_bytes() {
    let (address, requests) = serve(vec![Canned {
        status: 200,
        content_type: "application/zip",
        body: b"PK\x03\x04zip".to_vec(),
    }]);
    let bytes = api(&address, Some("t"), Locale::Es)
        .download_export(2, 7)
        .unwrap();
    assert_eq!(bytes, b"PK\x03\x04zip");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.target, "/api/v1/accounts/2/exports/7/download");
}

#[test]
fn export_download_of_a_processing_export_keeps_the_server_message() {
    let (address, _requests) = serve(vec![json(
        409,
        r#"{"error":{"code":"export.not_ready","message":"La exportación todavía se está procesando."}}"#,
    )]);
    let error = api(&address, Some("t"), Locale::Es)
        .download_export(2, 7)
        .unwrap_err();
    assert_eq!(
        error,
        AppError::Server {
            status: 409,
            code: "export.not_ready".into(),
            message: "La exportación todavía se está procesando.".into(),
        }
    );
}

#[test]
fn export_download_of_an_expired_export_keeps_the_server_message() {
    let (address, requests) = serve(vec![json(
        410,
        r#"{"error":{"code":"export.expired","message":"La exportación expiró y su archivo ya no está disponible."}}"#,
    )]);
    let error = api(&address, Some("t"), Locale::Es)
        .download_export(2, 7)
        .unwrap_err();
    assert_eq!(
        error,
        AppError::Server {
            status: 410,
            code: "export.expired".into(),
            message: "La exportación expiró y su archivo ya no está disponible.".into(),
        }
    );
    assert!(error.has_code(crate::domain::export::ERROR_EXPIRED));
    let request = requests.recv().unwrap();
    assert_eq!(request.target, "/api/v1/accounts/2/exports/7/download");
}

#[test]
fn export_delete_accepts_no_content() {
    let (address, requests) = serve(vec![Canned {
        status: 204,
        content_type: "text/plain",
        body: Vec::new(),
    }]);
    api(&address, Some("t"), Locale::Es)
        .delete_export(2, 7)
        .unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "DELETE");
    assert_eq!(request.target, "/api/v1/accounts/2/exports/7");
}

#[test]
fn received_invoice_search_sends_the_direction_and_reads_it_back() {
    let (address, requests) = serve(vec![json(
        200,
        r#"[{"id":3,"direction":"received","invoice_number":"S-9","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD"}]"#,
    )]);
    let filter = InvoiceFilter {
        direction: InvoiceDirection::Received,
        invoice_number: "S-".into(),
        ..InvoiceFilter::default()
    };
    let invoices = api(&address, Some("t"), Locale::Es)
        .search_invoices(9, &filter)
        .unwrap();
    assert_eq!(invoices[0].direction, InvoiceDirection::Received);
    let request = requests.recv().unwrap();
    assert_eq!(
        request.target,
        "/api/v1/accounts/9/invoices?direction=received&number=S-"
    );
}

#[test]
fn received_invoice_is_created_with_its_direction() {
    let (address, requests) = serve(vec![json(
        201,
        r#"{"id":5,"direction":"received","invoice_number":"S-1","date":"2026-11-20","client_id":2,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD"}"#,
    )]);
    let invoice = Invoice {
        direction: InvoiceDirection::Received,
        invoice_number: "S-1".into(),
        client_id: 2,
        ..Invoice::new()
    };
    let saved = api(&address, Some("t"), Locale::Es)
        .create_invoice(9, &invoice)
        .unwrap();
    assert_eq!(saved.direction, InvoiceDirection::Received);
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["direction"], "received");
}

#[test]
fn suggestion_maps_a_success_and_queries_rate_currency_first() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"available":true,"from":"USD","to":"VES","rate":36.5,"source":"BCV","source_url":"https://www.bcv.org.ve/","fetched_at":"2026-11-25T12:00:00Z","is_suggested":true,"disclaimer":"x"}"#,
    )]);
    let suggestion = api(&address, Some("t"), Locale::Es)
        .suggest_exchange_rate("USD", "VES")
        .unwrap();
    assert_eq!(suggestion.rate, 36.5);
    assert_eq!(suggestion.source, "BCV");
    assert_eq!(suggestion.source_url, "https://www.bcv.org.ve/");
    assert_eq!(suggestion.fetched_at, "2026-11-25T12:00:00Z");
    assert_eq!(suggestion.age_seconds, None);
    assert!(!suggestion.stale);
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/exchange-rates/suggestion?from=USD&to=VES"
    );
}

#[test]
fn suggestion_carries_the_age_and_stale_flag() {
    let (address, _requests) = serve(vec![
        json(
            200,
            r#"{"available":true,"from":"USD","to":"VES","rate":36.5,"source":"BCV","source_url":"u","fetched_at":"t","age_seconds":240,"stale":false}"#,
        ),
        json(
            200,
            r#"{"available":true,"from":"USD","to":"VES","rate":36.5,"source":"BCV","source_url":"u","fetched_at":"t","age_seconds":4000,"stale":true}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let fresh = client.suggest_exchange_rate("USD", "VES").unwrap();
    assert_eq!((fresh.age_seconds, fresh.stale), (Some(240), false));
    let old = client.suggest_exchange_rate("USD", "VES").unwrap();
    assert_eq!((old.age_seconds, old.stale), (Some(4000), true));
}

#[test]
fn suggestion_is_unavailable_when_the_server_says_so_or_fails() {
    let (address, _requests) = serve(vec![
        json(
            200,
            r#"{"available":false,"from":"USD","to":"VES","reason":"source_unavailable","disclaimer":"x"}"#,
        ),
        json(500, r#"{"error":{"code":"internal","message":"boom"}}"#),
        json(200, "<html>nope</html>"),
        json(
            200,
            r#"{"available":true,"from":"USD","to":"VES","rate":0,"source":"BCV","source_url":"u","fetched_at":"t"}"#,
        ),
        json(401, r#"{"error":{"code":"unauthorized","message":"x"}}"#),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    for _ in 0..5 {
        assert_eq!(client.suggest_exchange_rate("USD", "VES"), None);
    }
}

#[test]
fn suggestion_is_unavailable_when_the_server_is_unreachable() {
    let address = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    assert_eq!(
        api(&address, Some("t"), Locale::Es).suggest_exchange_rate("USD", "VES"),
        None
    );
}

#[test]
fn received_export_request_posts_the_direction() {
    let (address, requests) = serve(vec![json(
        202,
        r#"{"id":7,"direction":"received","status":"processing"}"#,
    )]);
    let export = api(&address, Some("t"), Locale::Es)
        .request_export(2, InvoiceDirection::Received, &[3], "2026-11-21T15:30:00")
        .unwrap();
    assert_eq!(export.direction, InvoiceDirection::Received);
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["direction"], "received");
}

const SESSION_JSON: &str = r#"{"token":"new","expires_at":"2026-11-21T11:00:00Z","refresh_token":"r2","user":{"id":3,"username":"ana"}}"#;

#[test]
fn login_tolerates_a_second_factor_answer() {
    let (address, _requests) = serve(vec![json(
        200,
        r#"{"mfa_required":true,"mfa_token":"m1","mfa_expires_at":"2026-11-21T10:05:00Z"}"#,
    )]);
    let outcome = api(&address, None, Locale::Es)
        .login("ana", "secret123")
        .unwrap();
    assert_eq!(
        outcome,
        LoginOutcome::MfaRequired(MfaChallenge {
            mfa_token: "m1".into(),
            expires_at: "2026-11-21T10:05:00Z".into(),
        })
    );
}

#[test]
fn login_without_session_or_challenge_is_an_unexpected_response() {
    let (address, _requests) = serve(vec![json(200, r#"{"token":"x"}"#)]);
    let error = api(&address, None, Locale::Es)
        .login("ana", "secret123")
        .unwrap_err();
    assert_eq!(error, AppError::UnexpectedResponse { status: 200 });
}

#[test]
fn refresh_sends_the_bearer_token_and_the_refresh_token_in_the_body() {
    let (address, requests) = serve(vec![json(200, SESSION_JSON)]);
    let result = api(&address, Some("old"), Locale::Es)
        .refresh("r1")
        .unwrap();
    assert_eq!(result.token, "new");
    assert_eq!(result.refresh_token, "r2");
    assert_eq!(result.expires_at, "2026-11-21T11:00:00Z");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/auth/refresh");
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer old")
    );
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body, serde_json::json!({"refresh_token": "r1"}));
}

#[test]
fn every_auth_401_code_ends_the_session() {
    for code in [
        "auth.token_expired",
        "auth.token_invalid",
        "auth.token_missing",
        "auth.refresh_invalid",
    ] {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"m"}}}}"#);
        assert_eq!(
            map_error(401, body.as_bytes()),
            AppError::Unauthorized {
                message: "m".into()
            },
            "{code}"
        );
    }
    let limited = br#"{"error":{"code":"auth.rate_limited","message":"slow down"}}"#;
    assert!(matches!(
        map_error(429, limited),
        AppError::Server { status: 429, .. }
    ));
}

#[test]
fn logout_posts_with_the_bearer_token_and_accepts_no_content() {
    let (address, requests) = serve(vec![Canned {
        status: 204,
        content_type: "application/json",
        body: Vec::new(),
    }]);
    api(&address, Some("tok"), Locale::Es).logout().unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/auth/logout");
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer tok")
    );
}

#[test]
fn current_user_reads_me() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"id":3,"username":"ana","display_name":"Ana","role":"user"}"#,
    )]);
    let user = api(&address, Some("tok"), Locale::Es)
        .current_user()
        .unwrap();
    assert_eq!(user.id, 3);
    assert_eq!(requests.recv().unwrap().target, "/api/v1/me");
}

const USER_JSON: &str = r#"{"id":3,"username":"ana","display_name":"Ana","role":"user","email":"ana@example.com","email_verified":true,"mfa_enabled":true}"#;

fn body_of(request: &Recorded) -> serde_json::Value {
    serde_json::from_slice(&request.body).unwrap()
}

fn bearer(request: &Recorded) -> Option<&str> {
    request.headers.get("authorization").map(String::as_str)
}

#[test]
fn users_carry_email_and_second_factor_flags_with_safe_defaults() {
    let (address, _requests) = serve(vec![
        json(200, USER_JSON),
        json(200, r#"{"id":4,"username":"bob","email":null}"#),
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let user = api.current_user().unwrap();
    assert_eq!(user.email.as_deref(), Some("ana@example.com"));
    assert!(user.email_verified && user.mfa_enabled);
    let bare = api.current_user().unwrap();
    assert_eq!(bare.email, None);
    assert!(!bare.email_verified && !bare.mfa_enabled);
}

#[test]
fn second_factor_login_posts_token_and_code_without_bearer() {
    let (address, requests) = serve(vec![json(200, SESSION_JSON)]);
    let result = api(&address, Some("stale"), Locale::En)
        .login_mfa("m1", "123456")
        .unwrap();
    assert_eq!(result.token, "new");
    assert_eq!(result.refresh_token, "r2");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/auth/login/mfa");
    assert_eq!(
        body_of(&request),
        serde_json::json!({"mfa_token": "m1", "code": "123456"})
    );
}

#[test]
fn second_factor_errors_keep_their_codes() {
    let (address, _requests) = serve(vec![
        json(
            422,
            r#"{"error":{"code":"mfa.code_invalid","message":"Código inválido"}}"#,
        ),
        json(
            401,
            r#"{"error":{"code":"mfa.token_invalid","message":"Vencido"}}"#,
        ),
    ]);
    let api = api(&address, None, Locale::Es);
    let invalid = api.login_mfa("m1", "000000").unwrap_err();
    assert!(invalid.has_code("mfa.code_invalid"));
    assert!(api.login_mfa("m1", "000000").unwrap_err().is_unauthorized());
}

#[test]
fn recovery_email_is_requested_with_the_token_and_returns_the_hint() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"email_hint":"a***@example.com","expires_at":"2026-11-21T10:10:00Z"}"#,
    )]);
    let sent = api(&address, None, Locale::Es)
        .send_mfa_email("m1")
        .unwrap();
    assert_eq!(sent.email_hint, "a***@example.com");
    assert_eq!(sent.expires_at, "2026-11-21T10:10:00Z");
    let request = requests.recv().unwrap();
    assert_eq!(request.target, "/api/v1/auth/login/mfa/email");
    assert_eq!(body_of(&request), serde_json::json!({"mfa_token": "m1"}));
}

#[test]
fn recovery_posts_the_email_code_and_reads_mfa_reset() {
    let session = r#"{"token":"new","expires_at":"2026-11-21T11:00:00Z","refresh_token":"r2","user":{"id":3,"username":"ana"},"mfa_reset":true}"#;
    let (address, requests) = serve(vec![json(200, session), json(200, SESSION_JSON)]);
    let api = api(&address, None, Locale::Es);
    let recovered = api.recover_mfa("m1", "654321").unwrap();
    assert!(recovered.mfa_reset);
    assert_eq!(recovered.login.token, "new");
    let request = requests.recv().unwrap();
    assert_eq!(request.target, "/api/v1/auth/login/mfa/recover");
    assert_eq!(
        body_of(&request),
        serde_json::json!({"mfa_token": "m1", "code": "654321"})
    );
    assert!(!api.recover_mfa("m1", "654321").unwrap().mfa_reset);
}

#[test]
fn setting_the_email_puts_it_with_the_bearer_token() {
    let (address, requests) = serve(vec![json(200, USER_JSON)]);
    let user = api(&address, Some("tok"), Locale::Es)
        .set_email("ana@example.com")
        .unwrap();
    assert_eq!(user.email.as_deref(), Some("ana@example.com"));
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.target, "/api/v1/me/email");
    assert_eq!(bearer(&request), Some("Bearer tok"));
    assert_eq!(
        body_of(&request),
        serde_json::json!({"email": "ana@example.com"})
    );
}

#[test]
fn email_verification_posts_the_code() {
    let (address, requests) = serve(vec![json(200, USER_JSON)]);
    let user = api(&address, Some("tok"), Locale::Es)
        .verify_email("123456")
        .unwrap();
    assert!(user.email_verified);
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/me/email/verify");
    assert_eq!(body_of(&request), serde_json::json!({"code": "123456"}));
}

#[test]
fn second_factor_setup_posts_nothing_and_reads_secret_url_and_qr() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"secret":"JBSWY3DP","otpauth_url":"otpauth://totp/x?secret=JBSWY3DP","qr_png_base64":"aGk="}"#,
    )]);
    let setup = api(&address, Some("tok"), Locale::Es).mfa_setup().unwrap();
    assert_eq!(setup.secret, "JBSWY3DP");
    assert_eq!(setup.otpauth_url, "otpauth://totp/x?secret=JBSWY3DP");
    assert_eq!(setup.qr_png_base64, "aGk=");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/me/mfa/setup");
    assert_eq!(bearer(&request), Some("Bearer tok"));
    assert!(request.body.is_empty());
}

#[test]
fn enabling_and_disabling_the_second_factor_send_their_bodies() {
    let (address, requests) = serve(vec![json(200, USER_JSON), json(200, USER_JSON)]);
    let api = api(&address, Some("tok"), Locale::Es);
    assert!(api.mfa_enable("secret123", "123456").unwrap().mfa_enabled);
    let enable = requests.recv().unwrap();
    assert_eq!(enable.method, "POST");
    assert_eq!(enable.target, "/api/v1/me/mfa/enable");
    assert_eq!(
        body_of(&enable),
        serde_json::json!({"password": "secret123", "code": "123456"})
    );
    api.mfa_disable("secret123", "654321").unwrap();
    let disable = requests.recv().unwrap();
    assert_eq!(disable.method, "POST");
    assert_eq!(disable.target, "/api/v1/me/mfa/disable");
    assert_eq!(
        body_of(&disable),
        serde_json::json!({"password": "secret123", "email_code": "654321"})
    );
}

#[test]
fn asking_for_the_disable_code_posts_without_a_body_and_reads_the_hint() {
    let (address, requests) = serve(vec![json(
        200,
        r#"{"email_hint":"a***@example.com","expires_at":"2030-01-01T00:10:00Z"}"#,
    )]);
    let sent = api(&address, Some("tok"), Locale::Es)
        .mfa_send_disable_email()
        .unwrap();
    assert_eq!(sent.email_hint, "a***@example.com");
    assert_eq!(sent.expires_at, "2030-01-01T00:10:00Z");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.target, "/api/v1/me/mfa/disable/email");
    assert_eq!(bearer(&request), Some("Bearer tok"));
    assert!(request.body.is_empty());
}

#[test]
fn withholding_subtrahend_round_trips_and_defaults_to_none() {
    use crate::domain::Withholding;
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":3,"name":"ISLR","rate":3,"base":"subtotal","subtrahend":400,"subtrahend_currency_code":"USD","subtrahend_currency_symbol":"$","is_default":false,"active":true},{"id":4,"name":"IVA","rate":75,"base":"taxes","subtrahend":null,"is_default":false,"active":true},{"id":5,"name":"Old","rate":1,"base":"subtotal","is_default":false,"active":true}]"#,
        ),
        json(
            201,
            r#"{"id":6,"name":"ISLR","rate":3,"base":"subtotal","subtrahend":400,"subtrahend_currency_code":"USD","subtrahend_currency_symbol":"$","is_default":false,"active":true}"#,
        ),
        json(
            201,
            r#"{"id":7,"name":"X","rate":3,"base":"subtotal","subtrahend":null,"is_default":false,"active":true}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let all = client.list_withholdings(9).unwrap();
    assert_eq!(all[0].subtrahend, Some(400.0));
    assert_eq!(all[0].subtrahend_currency_code, "USD");
    assert_eq!(all[0].subtrahend_currency_symbol, "$");
    assert_eq!(all[1].subtrahend, None);
    assert_eq!(all[2].subtrahend, None);
    let with = Withholding {
        name: "ISLR".into(),
        rate: 3.0,
        subtrahend: Some(400.0),
        subtrahend_currency_code: "USD".into(),
        subtrahend_currency_symbol: "$".into(),
        subtrahend_kind: crate::domain::SubtrahendKind::Fixed,
        ..Withholding::new()
    };
    let created = client.create_withholding(9, &with).unwrap();
    assert_eq!(created.subtrahend, Some(400.0));
    assert_eq!(created.subtrahend_currency_code, "USD");
    let without = Withholding {
        name: "X".into(),
        ..Withholding::new()
    };
    client.create_withholding(9, &without).unwrap();
    let _list = requests.recv().unwrap();
    let first: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(first["subtrahend"], 400.0);
    assert_eq!(first["subtrahend_currency_code"], "USD");
    assert_eq!(first["subtrahend_currency_symbol"], "$");
    let second: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert!(second["subtrahend"].is_null());
    assert!(second["subtrahend_currency_code"].is_null());
    assert!(second["subtrahend_currency_symbol"].is_null());
}

#[test]
fn invoice_withholding_subtrahend_is_read_and_sent() {
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USD","items":[{"description":"x","quantity":1,"unit_price":1000}],"withholdings":[{"id":7,"withholding_id":3,"name":"ISLR","rate":3,"base":"subtotal","subtrahend":10,"subtrahend_currency_code":"USD","subtrahend_currency_symbol":"$","subtrahend_converted":400,"amount":20}]}]"#,
        ),
        json(
            201,
            r#"{"id":5,"invoice_number":"F1","date":"2026-11-20","client_id":2,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD"}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let invoices = client
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap();
    assert_eq!(invoices[0].withholdings[0].subtrahend, Some(10.0));
    assert_eq!(invoices[0].withholdings[0].subtrahend_currency_code, "USD");
    assert_eq!(invoices[0].withholdings[0].subtrahend_currency_symbol, "$");
    assert_eq!(invoices[0].withholdings_total(), 0.0);
    let _search = requests.recv().unwrap();
    let invoice = Invoice {
        invoice_number: "F1".into(),
        client_id: 2,
        withholdings: invoices[0].withholdings.clone(),
        ..Invoice::new()
    };
    client.create_invoice(9, &invoice).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["withholdings"][0]["subtrahend"], 10.0);
    assert_eq!(body["withholdings"][0]["subtrahend_currency_code"], "USD");
    assert_eq!(body["withholdings"][0]["subtrahend_currency_symbol"], "$");
}

#[test]
fn invoice_rate_source_is_read_and_only_sent_when_set() {
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USDT","exchange_rate_source":"binance_p2p"},{"id":2,"invoice_number":"2","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USD","exchange_rate_source":null},{"id":3,"invoice_number":"3","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USD"}]"#,
        ),
        json(
            201,
            r#"{"id":5,"invoice_number":"F1","date":"2026-11-20","client_id":2,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USDT","exchange_rate_source":"binance_p2p"}"#,
        ),
        json(
            201,
            r#"{"id":6,"invoice_number":"F2","date":"2026-11-20","client_id":2,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USDT"}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let invoices = client
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap();
    assert_eq!(
        invoices[0].exchange_rate_source.as_deref(),
        Some("binance_p2p")
    );
    assert_eq!(invoices[1].exchange_rate_source, None);
    assert_eq!(invoices[2].exchange_rate_source, None);
    let _ = requests.recv().unwrap();

    let created = client.create_invoice(9, &invoices[0]).unwrap();
    assert_eq!(created.exchange_rate_source.as_deref(), Some("binance_p2p"));
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["exchange_rate_source"], "binance_p2p");
    assert_eq!(body["rate_currency_code"], "USDT");

    let manual = Invoice {
        exchange_rate_source: None,
        ..invoices[0].clone()
    };
    client.create_invoice(9, &manual).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert!(body.get("exchange_rate_source").is_none());
}

const BACKUP_JSON: &str = r#"{"id":4,"kind":"scheduled","status":"succeeded","file_name":"backup-20261125T020000Z.tar.gz","size_bytes":2048,"sha256":"abc","error":null,"created_by":null,"created_at":"2026-11-25T02:00:00Z","started_at":"2026-11-25T02:00:01Z","finished_at":"2026-11-25T02:00:09Z"}"#;

const BACKUP_SETTINGS_JSON: &str = r#"{"enabled":true,"frequency":"weekly","weekday":"friday","day_of_month":null,"time":"03:30","timezone":"America/Caracas","retention":14,"next_run_at":"2026-11-27T07:30:00Z"}"#;

#[test]
fn backup_settings_are_read_and_saved_on_the_admin_route() {
    use crate::application::ports::BackupPort;
    use crate::domain::backup::{Frequency, Weekday};
    let (address, requests) = serve(vec![
        json(200, BACKUP_SETTINGS_JSON),
        json(200, BACKUP_SETTINGS_JSON),
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let settings = api.get_backup_settings().unwrap();
    assert!(settings.enabled);
    assert_eq!(settings.frequency, Frequency::Weekly);
    assert_eq!(settings.weekday, Some(Weekday::Friday));
    assert_eq!(settings.day_of_month, None);
    assert_eq!(settings.retention, 14);
    assert_eq!(
        settings.next_run_at.as_deref(),
        Some("2026-11-27T07:30:00Z")
    );
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.target, "/api/v1/admin/backups/settings");

    api.put_backup_settings(&settings.normalized()).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.target, "/api/v1/admin/backups/settings");
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({"enabled":true,"frequency":"weekly","weekday":"friday","day_of_month":null,"time":"03:30","timezone":"America/Caracas","retention":14})
    );
}

#[test]
fn backups_are_listed_queued_and_deleted() {
    use crate::application::ports::BackupPort;
    use crate::domain::backup::{BackupKind, BackupStatus};
    let (address, requests) = serve(vec![
        json(200, &format!("[{BACKUP_JSON}]")),
        json(
            202,
            r#"{"id":5,"kind":"manual","status":"pending","created_at":"2026-11-25T10:00:00Z"}"#,
        ),
        Canned {
            status: 204,
            content_type: "text/plain",
            body: Vec::new(),
        },
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let list = api.list_backups().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].kind, BackupKind::Scheduled);
    assert_eq!(list[0].status, BackupStatus::Succeeded);
    assert_eq!(list[0].size_bytes, Some(2048));
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("GET", "/api/v1/admin/backups")
    );

    let queued = api.create_backup().unwrap();
    assert_eq!(queued.status, BackupStatus::Pending);
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("POST", "/api/v1/admin/backups")
    );

    api.delete_backup(5).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("DELETE", "/api/v1/admin/backups/5")
    );
}

#[test]
fn backup_download_returns_the_archive_bytes() {
    use crate::application::ports::BackupPort;
    let (address, requests) = serve(vec![Canned {
        status: 200,
        content_type: "application/gzip",
        body: b"\x1f\x8bdata".to_vec(),
    }]);
    let bytes = api(&address, Some("t"), Locale::Es)
        .download_backup(4)
        .unwrap();
    assert_eq!(bytes, b"\x1f\x8bdata");
    let request = requests.recv().unwrap();
    assert_eq!(request.target, "/api/v1/admin/backups/4/download");
}

#[test]
fn backup_errors_keep_the_code_and_message() {
    use crate::application::ports::BackupPort;
    let (address, _requests) = serve(vec![
        json(
            409,
            r#"{"error":{"code":"backup.already_running","message":"Ya hay un respaldo en curso."}}"#,
        ),
        json(
            422,
            r#"{"error":{"code":"backup.time_invalid","message":"Hora inválida."}}"#,
        ),
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let error = api.create_backup().unwrap_err();
    assert!(error.has_code(crate::domain::backup::ERROR_ALREADY_RUNNING));
    let error = api
        .put_backup_settings(&crate::domain::BackupSettings::default())
        .unwrap_err();
    assert_eq!(error.server_message(), Some("Hora inválida."));
}

const MOVEMENT_JSON: &str = r#"{"id":9,"bank_account_id":3,"import_id":1,"booked_on":"2026-11-30","reference":"000123","description":"PAGO","amount":-100.5,"amount_cents":-10050,"direction":"debit","balance":null,"balance_cents":null,"bank_tx_code":null,"line_no":1,"reconciliation_status":"MATCHED","linked_invoice_id":5}"#;

#[test]
fn bank_accounts_use_the_contract_paths_and_bodies() {
    use crate::application::ports::BankPort;
    use crate::domain::bank::BankAccount;
    let account = r#"{"id":3,"bank_code":"0134","bank_name":"Banesco","alias":"Main","account_mask":"0134****1234","currency_code":"VES","movement_count":4,"created_at":"2026-11-20T10:00:00Z"}"#;
    let (address, requests) = serve(vec![
        json(200, &format!("[{account}]")),
        json(201, account),
        json(200, account),
        Canned {
            status: 204,
            content_type: "text/plain",
            body: Vec::new(),
        },
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let list = api.list_bank_accounts(2).unwrap();
    assert_eq!(list[0].id, Some(3));
    assert_eq!(list[0].bank_name.as_deref(), Some("Banesco"));
    assert_eq!(list[0].movement_count, 4);
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("GET", "/api/v1/accounts/2/bank-accounts")
    );

    let mut form = BankAccount {
        alias: " Main ".into(),
        account_mask: "0134****1234".into(),
        ..BankAccount::default()
    };
    api.create_bank_account(2, &form).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    let sent: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(sent["bank_code"], "0134");
    assert_eq!(sent["alias"], "Main");
    assert_eq!(sent["currency_code"], "VES");

    form.id = Some(3);
    api.update_bank_account(2, &form).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("PUT", "/api/v1/accounts/2/bank-accounts/3")
    );
    api.delete_bank_account(2, 3).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("DELETE", "/api/v1/accounts/2/bank-accounts/3")
    );
}

#[test]
fn statement_preview_is_a_dry_run_multipart_and_import_is_not() {
    use crate::application::ports::BankPort;
    let dir = std::env::temp_dir().join(format!("facturador-bank-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("statement.txt");
    std::fs::write(&file, b"row data").unwrap();
    let (address, requests) = serve(vec![
        json(
            200,
            r#"{"dry_run":true,"format":"BANESCO_TXT","period_from":"2026-11-01","period_to":"2026-11-30","opening_balance_cents":1000,"closing_balance_cents":2000,"rows_total":2,"rows_new":1,"rows_duplicated":1,"total_credits_cents":5000,"total_debits_cents":-4000,"rows":[{"line_no":1,"booked_on":"2026-11-30","reference":"000123","description":"PAGO","amount_cents":5000,"direction":"credit","is_duplicate":false},{"line_no":2,"booked_on":"2026-11-29","reference":"000124","description":"CARGO","amount_cents":-4000,"direction":"debit","is_duplicate":true}]}"#,
        ),
        json(
            201,
            r#"{"id":4,"bank_account_id":3,"format":"BANESCO_TXT","file_name":"statement.txt","file_sha256":"x","status":"COMPLETED","period_from":"2026-11-01","period_to":"2026-11-30","rows_total":2,"rows_inserted":1,"rows_duplicated":1,"error_code":null,"error_line":null,"uploaded_at":"2026-11-30T10:00:00Z"}"#,
        ),
        json(
            409,
            r#"{"error":{"code":"statement.already_imported","message":"Ya importado"}}"#,
        ),
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let preview = api.preview_statement(2, 3, &file).unwrap();
    assert_eq!(preview.format, "BANESCO_TXT");
    assert_eq!(preview.rows_new, 1);
    assert_eq!(preview.total_debits_cents, -4000);
    assert!(preview.rows[1].is_duplicate);
    assert_eq!(preview.rows[0].booked_on, "2026-11-30");
    let request = requests.recv().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(
        request.target,
        "/api/v1/accounts/2/bank-accounts/3/statements?dry_run=true"
    );
    assert!(
        request
            .headers
            .get("content-type")
            .is_some_and(|v| v.starts_with("multipart/form-data"))
    );
    let text = String::from_utf8_lossy(&request.body);
    assert!(text.contains("name=\"file\""), "{text}");
    assert!(text.contains("filename=\"statement.txt\""), "{text}");
    assert!(text.contains("row data"));

    let imported = api.import_statement(2, 3, &file).unwrap();
    assert_eq!(imported.id, 4);
    assert_eq!(imported.rows_inserted, 1);
    assert_eq!(imported.rows_duplicated, 1);
    assert_eq!(
        imported.status,
        crate::domain::bank::ImportStatus::Completed
    );
    let request = requests.recv().unwrap();
    assert_eq!(
        request.target,
        "/api/v1/accounts/2/bank-accounts/3/statements"
    );

    let error = api.import_statement(2, 3, &file).unwrap_err();
    assert!(error.has_code("statement.already_imported"));
    requests.recv().unwrap();
    let missing = api
        .preview_statement(2, 3, &dir.join("missing.txt"))
        .unwrap_err();
    assert!(matches!(missing, AppError::LocalFile { .. }));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn statement_history_uses_its_path() {
    use crate::application::ports::BankPort;
    let (address, requests) = serve(vec![json(
        200,
        r#"[{"id":4,"bank_account_id":3,"format":null,"file_name":"a.pdf","file_sha256":"x","status":"FAILED","period_from":null,"period_to":null,"rows_total":0,"rows_inserted":0,"rows_duplicated":0,"error_code":"statement.validation_failed","error_line":7,"uploaded_at":"2026-11-30T10:00:00Z"}]"#,
    )]);
    let api = api(&address, Some("t"), Locale::Es);
    let history = api.list_statements(2, 3).unwrap();
    assert_eq!(history[0].status, crate::domain::bank::ImportStatus::Failed);
    assert_eq!(history[0].error_line, Some(7));
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/2/bank-accounts/3/statements"
    );
}

#[test]
fn movements_send_only_the_filters_that_are_set_and_parse_the_status() {
    use crate::application::ports::BankPort;
    use crate::domain::bank::{MovementDirection, MovementFilter, MovementStatus};
    let (address, requests) = serve(vec![
        json(200, &format!("[{MOVEMENT_JSON}]")),
        json(200, "[]"),
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let filter = MovementFilter {
        status: Some(MovementStatus::Unmatched),
        direction: Some(MovementDirection::Credit),
        query: " 0123 ".into(),
        amount: "92.072,43".into(),
        date_from: "2026-11-01".into(),
        bank_account_id: Some(3),
        limit: Some(100),
        offset: Some(200),
        ..MovementFilter::default()
    };
    let movements = api.list_movements(2, &filter).unwrap();
    assert_eq!(movements[0].amount_cents, -10050);
    assert_eq!(movements[0].booked_on, "2026-11-30");
    assert_eq!(movements[0].status, MovementStatus::Matched);
    assert_eq!(movements[0].linked_invoice_id, Some(5));
    let target = requests.recv().unwrap().target;
    let (path, query) = target.split_once('?').unwrap();
    assert_eq!(path, "/api/v1/accounts/2/bank-movements");
    for pair in [
        "status=UNMATCHED",
        "direction=credit",
        "q=0123",
        "from=2026-11-01",
        "bank_account_id=3",
        "limit=100",
        "offset=200",
    ] {
        assert!(query.split('&').any(|p| p == pair), "{pair} in {query}");
    }
    assert!(query.contains("amount=92.072%2C43") || query.contains("amount=92.072,43"));
    assert!(!query.contains("to="), "{query}");

    api.list_movements(2, &MovementFilter::default()).unwrap();
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/2/bank-movements"
    );
}

#[test]
fn bank_links_parse_the_summary_and_send_the_confirm_flag() {
    use crate::application::ports::BankPort;
    use crate::domain::bank::LinkRequest;
    let summary = format!(
        r#"{{"currency_code":"VES","links":[{{"id":1,"invoice_id":5,"movement_id":9,"linked_by":1,"linked_at":"2026-11-30T10:00:00Z","movement":{MOVEMENT_JSON}}}],"applied":100.5,"applied_cents":10050,"amount_due":null,"amount_due_cents":null,"remaining":null,"remaining_cents":null}}"#
    );
    let full = summary.replace(
        r#""amount_due_cents":null,"remaining":null,"remaining_cents":null"#,
        r#""amount_due_cents":20000,"remaining":0,"remaining_cents":9950"#,
    );
    let (address, requests) = serve(vec![
        json(200, &full),
        json(
            422,
            r#"{"error":{"code":"reconciliation.amount_mismatch","message":"No coincide"}}"#,
        ),
        json(201, &summary),
        Canned {
            status: 204,
            content_type: "text/plain",
            body: Vec::new(),
        },
    ]);
    let api = api(&address, Some("t"), Locale::Es);
    let links = api.invoice_links(2, 5).unwrap();
    assert_eq!(links.applied_cents, 10050);
    assert_eq!(links.amount_due_cents, Some(20000));
    assert_eq!(links.remaining_cents, Some(9950));
    assert_eq!(links.links[0].movement.reference, "000123");
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/accounts/2/invoices/5/bank-links"
    );

    let first = LinkRequest {
        movement_id: 9,
        confirm_amount_mismatch: false,
        mark_paid: true,
    };
    let error = api.link_movement(2, 5, &first).unwrap_err();
    assert!(error.has_code(crate::domain::bank::ERROR_AMOUNT_MISMATCH));
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("POST", "/api/v1/accounts/2/invoices/5/bank-links")
    );
    let sent: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(sent["movement_id"], 9);
    assert_eq!(sent["confirm_amount_mismatch"], false);
    assert_eq!(sent["mark_paid"], true);

    let confirmed = LinkRequest {
        confirm_amount_mismatch: true,
        ..first
    };
    let links = api.link_movement(2, 5, &confirmed).unwrap();
    assert_eq!(links.amount_due_cents, None);
    assert_eq!(links.remaining_cents, None);
    let sent: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(sent["confirm_amount_mismatch"], true);

    api.unlink_movement(2, 5, 9).unwrap();
    let request = requests.recv().unwrap();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("DELETE", "/api/v1/accounts/2/invoices/5/bank-links/9")
    );
}

#[test]
fn tax_keys_and_tax_base_withholdings_round_trip_through_the_dtos() {
    use crate::domain::{InvoiceTax, InvoiceWithholding, WithholdingBase};
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":1.0,"rate_currency_code":"VES","items":[{"description":"x","quantity":1,"unit_price":1000}],"taxes":[{"id":1,"tax_id":1,"key":"t1","name":"IVA","rate":16,"amount":160}],"withholdings":[{"id":1,"withholding_id":2,"name":"Ret. IVA","rate":75,"base":"tax","base_tax_key":"t1","amount":120}]}]"#,
        ),
        json(
            201,
            r#"{"id":5,"invoice_number":"F1","date":"2026-11-20","client_id":2,"currency_code":"VES","exchange_rate":1.0,"rate_currency_code":"VES"}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let loaded = client
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap()
        .remove(0);
    assert_eq!(loaded.taxes[0].key, "t1");
    assert_eq!(loaded.withholdings[0].base, WithholdingBase::Tax);
    assert_eq!(loaded.withholdings[0].base_tax_key.as_deref(), Some("t1"));
    assert_eq!(loaded.withholdings_total(), 120.0);
    let _ = requests.recv().unwrap();

    let invoice = Invoice {
        invoice_number: "F1".into(),
        client_id: 2,
        taxes: vec![
            InvoiceTax {
                id: None,
                tax_id: Some(1),
                key: "t1".into(),
                name: "IVA".into(),
                rate: 16.0,
            },
            InvoiceTax {
                id: None,
                tax_id: None,
                key: String::new(),
                name: "Otro".into(),
                rate: 1.0,
            },
        ],
        withholdings: vec![InvoiceWithholding {
            base: WithholdingBase::Tax,
            base_tax_key: Some("t1".into()),
            ..loaded.withholdings[0].clone()
        }],
        ..Invoice::new()
    };
    client.create_invoice(9, &invoice).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["taxes"][0]["key"], "t1");
    assert!(body["taxes"][1].get("key").is_none());
    assert_eq!(body["withholdings"][0]["base"], "tax");
    assert_eq!(body["withholdings"][0]["base_tax_key"], "t1");
}

#[test]
fn older_responses_without_keys_still_parse() {
    use crate::domain::WithholdingBase;
    let (address, _requests) = serve(vec![json(
        200,
        r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","taxes":[{"tax_id":1,"name":"IVA","rate":16}],"withholdings":[{"name":"ISLR","rate":2,"base":"subtotal"}]}]"#,
    )]);
    let invoice = api(&address, Some("t"), Locale::Es)
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap()
        .remove(0);
    assert_eq!(invoice.taxes[0].key, "");
    assert_eq!(invoice.withholdings[0].base, WithholdingBase::Subtotal);
    assert_eq!(invoice.withholdings[0].base_tax_key, None);
}

#[test]
fn withholding_catalog_round_trips_the_tax_base() {
    use crate::domain::{Withholding, WithholdingBase};
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":3,"name":"Ret IVA","rate":100,"base":"tax","base_tax_id":1,"is_default":false,"active":true},{"id":4,"name":"Old","rate":2,"base":"subtotal","is_default":false,"active":true}]"#,
        ),
        json(
            201,
            r#"{"id":5,"name":"Ret IVA","rate":100,"base":"tax","base_tax_id":1,"is_default":false,"active":true}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let all = client.list_withholdings(9).unwrap();
    assert_eq!(all[0].base, WithholdingBase::Tax);
    assert_eq!(all[0].base_tax_id, Some(1));
    assert_eq!(all[1].base_tax_id, None);
    let _ = requests.recv().unwrap();
    let mut w = Withholding {
        name: "Ret IVA".into(),
        rate: 100.0,
        base: WithholdingBase::Tax,
        base_tax_id: Some(1),
        ..Withholding::new()
    };
    client.create_withholding(9, &w).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["base"], "tax");
    assert_eq!(body["base_tax_id"], 1);
    w.base = WithholdingBase::Taxes;
    assert_eq!(super::dto::WithholdingInput::from(&w).base_tax_id, None);
}

#[test]
fn catalog_withholding_round_trips_the_subtrahend_kind_and_factor() {
    use crate::domain::{SubtrahendKind, Withholding};
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":1,"name":"ISLR","rate":3,"base":"subtotal","subtrahend":null,"subtrahend_currency_code":null,"subtrahend_currency_symbol":null,"subtrahend_kind":"tax_unit_factor","subtrahend_factor":83.3334,"is_default":false,"active":true},{"id":2,"name":"Old fixed","rate":2,"base":"subtotal","subtrahend":400,"subtrahend_currency_code":"VES","subtrahend_currency_symbol":"Bs","is_default":false,"active":true},{"id":3,"name":"Old plain","rate":2,"base":"subtotal","is_default":false,"active":true}]"#,
        ),
        json(
            201,
            r#"{"id":4,"name":"ISLR","rate":3,"base":"subtotal","subtrahend_kind":"tax_unit_factor","subtrahend_factor":90,"is_default":false,"active":true}"#,
        ),
        json(
            201,
            r#"{"id":5,"name":"Fixed","rate":3,"base":"subtotal","subtrahend":10,"subtrahend_currency_code":"USD","subtrahend_currency_symbol":"$","subtrahend_kind":"fixed","is_default":false,"active":true}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let all = client.list_withholdings(9).unwrap();
    assert_eq!(all[0].subtrahend_kind, SubtrahendKind::TaxUnitFactor);
    assert_eq!(all[0].subtrahend_factor, Some(83.3334));
    // Responses of an older server infer the kind from the amount.
    assert_eq!(all[1].subtrahend_kind, SubtrahendKind::Fixed);
    assert_eq!(all[2].subtrahend_kind, SubtrahendKind::None);
    assert_eq!(all[2].subtrahend_factor, None);
    let _ = requests.recv().unwrap();

    let mut w = Withholding {
        name: "ISLR".into(),
        rate: 3.0,
        // A leftover amount never travels with a tax unit kind.
        subtrahend: Some(5.0),
        ..Withholding::new()
    };
    w.set_kind(SubtrahendKind::TaxUnitFactor);
    assert_eq!(w.subtrahend_factor, Some(83.3334));
    w.subtrahend_factor = Some(90.0);
    let created = client.create_withholding(9, &w).unwrap();
    assert_eq!(created.subtrahend_factor, Some(90.0));
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["subtrahend_kind"], "tax_unit_factor");
    assert_eq!(body["subtrahend_factor"], 90.0);
    assert!(body["subtrahend"].is_null());
    assert!(body["subtrahend_currency_code"].is_null());

    let fixed = Withholding {
        name: "Fixed".into(),
        rate: 3.0,
        subtrahend: Some(10.0),
        subtrahend_currency_code: "USD".into(),
        subtrahend_currency_symbol: "$".into(),
        subtrahend_kind: SubtrahendKind::Fixed,
        subtrahend_factor: Some(90.0),
        ..Withholding::new()
    };
    client.create_withholding(9, &fixed).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    assert_eq!(body["subtrahend_kind"], "fixed");
    assert_eq!(body["subtrahend"], 10.0);
    assert_eq!(body["subtrahend_currency_code"], "USD");
    assert!(body["subtrahend_factor"].is_null());
}

#[test]
fn invoice_withholding_round_trips_kind_factor_and_tax_unit_value() {
    use crate::domain::SubtrahendKind;
    let (address, requests) = serve(vec![
        json(
            200,
            r#"[{"id":1,"invoice_number":"1","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":1.0,"rate_currency_code":"VES","withholdings":[{"name":"ISLR","rate":3,"base":"subtotal","subtrahend":107.5,"subtrahend_currency_code":"VES","subtrahend_currency_symbol":"Bs","subtrahend_kind":"tax_unit_factor","subtrahend_factor":83.3334,"tax_unit_value":43},{"name":"Old","rate":2,"base":"subtotal","subtrahend":400,"subtrahend_currency_code":"VES","subtrahend_currency_symbol":"Bs"},{"name":"Older","rate":2,"base":"subtotal"}]}]"#,
        ),
        json(
            201,
            r#"{"id":2,"invoice_number":"2","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":1.0,"rate_currency_code":"VES","withholdings":[]}"#,
        ),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let invoice = client
        .search_invoices(9, &InvoiceFilter::default())
        .unwrap()
        .remove(0);
    let w = &invoice.withholdings;
    assert_eq!(w[0].subtrahend_kind, SubtrahendKind::TaxUnitFactor);
    assert_eq!(w[0].subtrahend_factor, Some(83.3334));
    assert_eq!(w[0].tax_unit_value, Some(43.0));
    assert_eq!(w[0].effective_subtrahend(), Some(107.5));
    assert_eq!(w[1].subtrahend_kind, SubtrahendKind::Fixed);
    assert_eq!(w[1].tax_unit_value, None);
    assert_eq!(w[2].subtrahend_kind, SubtrahendKind::None);
    let _ = requests.recv().unwrap();

    client.create_invoice(9, &invoice).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests.recv().unwrap().body).unwrap();
    let sent = &body["withholdings"];
    // The server computes the tax unit subtrahend: only kind and factor go.
    assert_eq!(sent[0]["subtrahend_kind"], "tax_unit_factor");
    assert_eq!(sent[0]["subtrahend_factor"], 83.3334);
    assert!(sent[0]["subtrahend"].is_null());
    assert!(sent[0].get("tax_unit_value").is_none());
    assert_eq!(sent[1]["subtrahend_kind"], "fixed");
    assert_eq!(sent[1]["subtrahend"], 400.0);
    assert!(sent[1]["subtrahend_factor"].is_null());
    assert_eq!(sent[2]["subtrahend_kind"], "none");
}

#[test]
fn tax_unit_on_a_date_maps_a_value_and_treats_every_failure_as_unavailable() {
    let (address, requests) = serve(vec![
        json(
            200,
            r#"{"id":2,"valid_from":"2025-06-02","value":43,"gazette_ref":"Gaceta 43.140","source":"seed","created_at":"2025-06-02T00:00:00Z"}"#,
        ),
        json(
            422,
            r#"{"error":{"code":"tax_unit.unavailable","message":"x"}}"#,
        ),
        json(200, r#"{"id":1,"valid_from":"2023-01-01","value":0}"#),
        json(200, "<html>nope</html>"),
    ]);
    let client = api(&address, Some("t"), Locale::Es);
    let unit = client.tax_unit_on("2026-11-20").unwrap();
    assert_eq!(unit.value, 43.0);
    assert_eq!(unit.valid_from, "2025-06-02");
    assert_eq!(unit.gazette_ref.as_deref(), Some("Gaceta 43.140"));
    assert_eq!(
        requests.recv().unwrap().target,
        "/api/v1/tax-units/on/2026-11-20"
    );
    for _ in 0..3 {
        assert_eq!(client.tax_unit_on("2020-01-01"), None);
    }
}
