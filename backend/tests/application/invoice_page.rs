//! The paged invoice list and the dashboard summary through the service: the
//! guards of the list apply, and a page reads the full view once, for the
//! notes of the page only.

use facturas_backend::domain::client::ClientInput;
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::domain::invoice::InvoiceFilterInput;
use facturas_backend::domain::invoice_page::{InvoicePageInput, InvoiceSort};

use crate::{code, invoice_input, shared_world, world};

async fn five_notes(w: &crate::World) -> Vec<i64> {
    let client = w
        .services
        .clients
        .create(
            &w.owner,
            w.owner.id,
            &ClientInput {
                name: "Acme".into(),
                document_type: "RIF".into(),
                document_number: "J-1".into(),
                ..ClientInput::default()
            },
        )
        .await
        .unwrap()
        .id;
    let mut ids = Vec::new();
    for day in 1..=5 {
        let mut input = invoice_input("", client);
        input.date = format!("2026-11-{day:02}");
        ids.push(
            w.services
                .invoices
                .create(&w.owner, w.owner.id, input)
                .await
                .unwrap()
                .invoice
                .id,
        );
    }
    ids
}

fn page_of(page: u32, page_size: u32, sort: InvoiceSort) -> InvoicePageInput {
    InvoicePageInput {
        filter: InvoiceFilterInput::default(),
        page: Some(page),
        page_size: Some(page_size),
        sort,
    }
}

#[tokio::test]
async fn a_page_reads_the_full_view_once_and_only_for_its_own_notes() {
    let w = shared_world().await;
    let ids = five_notes(&w).await;
    let page = w
        .services
        .invoices
        .page(&w.reader, w.owner.id, &page_of(2, 2, InvoiceSort::DateDesc))
        .await
        .unwrap();
    let shown: Vec<i64> = page.invoices.iter().map(|view| view.invoice.id).collect();
    assert_eq!(shown, vec![ids[2], ids[1]]);
    assert_eq!(page.count, 5);
    assert_eq!(page.ids, vec![ids[4], ids[3], ids[2], ids[1], ids[0]]);
    assert_eq!(page.display_currency, "USD");
    // 5 notes of 2 x 50 = 100.
    assert_eq!(page.totals.converted, 500.0);
    assert_eq!(w.memory.calls("invoices.list_entries"), 1);
    assert_eq!(w.memory.calls("invoices.find_many"), 1);
    // Past the end nothing is read at all.
    let beyond = w
        .services
        .invoices
        .page(&w.owner, w.owner.id, &page_of(9, 2, InvoiceSort::DateAsc))
        .await
        .unwrap();
    assert!(beyond.invoices.is_empty());
    assert_eq!(beyond.count, 5);
    assert_eq!(w.memory.calls("invoices.find_many"), 1);
}

#[tokio::test]
async fn the_page_and_the_summary_are_refused_to_whoever_cannot_read_the_list() {
    let w = shared_world().await;
    five_notes(&w).await;
    let listed = code(
        w.services
            .invoices
            .list(&w.stranger, w.owner.id, &InvoiceFilterInput::default())
            .await,
    );
    assert_eq!(
        code(
            w.services
                .invoices
                .page(&w.stranger, w.owner.id, &InvoicePageInput::default())
                .await
        ),
        listed
    );
    assert_eq!(
        code(
            w.services
                .invoices
                .summary(&w.stranger, w.owner.id, "USD", "2026-11-20")
                .await
        ),
        listed
    );
    assert_eq!(w.memory.calls("invoices.list_entries"), 0);
    w.services
        .invoices
        .summary(&w.reader, w.owner.id, "USD", "2026-11-20")
        .await
        .expect("a reader reads the summary");
}

#[tokio::test]
async fn invalid_page_and_summary_parameters_are_refused_before_any_note_is_read() {
    let w = world();
    let invoices = &w.services.invoices;
    for (page, size) in [(0, 25), (1, 0)] {
        assert_eq!(
            code(
                invoices
                    .page(
                        &w.owner,
                        w.owner.id,
                        &page_of(page, size, InvoiceSort::DateDesc)
                    )
                    .await
            ),
            ErrorCode::RequestInvalidQuery
        );
    }
    for (currency, today) in [
        ("", "2026-11-20"),
        (" ", "2026-11-20"),
        ("USD", ""),
        ("USD", "20/11/2026"),
    ] {
        assert_eq!(
            code(
                invoices
                    .summary(&w.owner, w.owner.id, currency, today)
                    .await
            ),
            ErrorCode::RequestInvalidQuery,
            "{currency:?} {today:?}"
        );
    }
    assert_eq!(w.memory.calls("invoices.list_entries"), 0);
}

#[tokio::test]
async fn the_summary_lists_each_recent_note_once_with_one_read_of_the_views() {
    let w = world();
    let ids = five_notes(&w).await;
    let summary = w
        .services
        .invoices
        .summary(&w.owner, w.owner.id, "usd ", "2026-11-20")
        .await
        .unwrap();
    assert_eq!(summary.summary.display_currency, "USD");
    assert_eq!(summary.summary.issued.count, 5);
    assert_eq!(summary.summary.issued.month_count, 5);
    let recent: Vec<i64> = summary.recent.iter().map(|view| view.invoice.id).collect();
    assert_eq!(recent, vec![ids[4], ids[3], ids[2], ids[1], ids[0]]);
    assert_eq!(summary.issued_recent.len(), 5);
    assert!(summary.received_recent.is_empty());
    assert_eq!(w.memory.calls("invoices.list_entries"), 2);
    assert_eq!(w.memory.calls("invoices.find_many"), 1);
}
