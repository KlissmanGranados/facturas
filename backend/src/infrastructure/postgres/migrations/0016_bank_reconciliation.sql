-- Reconciliation: links a bank movement to the invoice it pays. One movement
-- pays at most one invoice (UNIQUE on bank_movement_id); one invoice may be
-- paid by several movements (partial payments).
--
-- ON DELETE: deleting an invoice removes its links (CASCADE); the movements
-- are put back to UNMATCHED by the invoice repository in the same transaction
-- (a plain FK cannot update the other table). Deleting a movement that still
-- has a link is refused (NO ACTION): deleting a statement with matched
-- movements is checked beforehand by the statement repository and answers 409.
CREATE TABLE invoice_bank_links (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invoice_id BIGINT NOT NULL,
    bank_movement_id BIGINT NOT NULL,
    linked_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    linked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT invoice_bank_links_invoice_fkey FOREIGN KEY (invoice_id, owner_id)
        REFERENCES invoices (id, owner_id) ON DELETE CASCADE,
    CONSTRAINT invoice_bank_links_movement_fkey FOREIGN KEY (bank_movement_id, owner_id)
        REFERENCES bank_movements (id, owner_id),
    CONSTRAINT invoice_bank_links_movement_key UNIQUE (bank_movement_id)
);

COMMENT ON TABLE invoice_bank_links IS 'Bank movements applied to invoices (payment receipts).';
COMMENT ON COLUMN invoice_bank_links.invoice_id IS 'Invoice paid (issued: collected, received: paid).';
COMMENT ON COLUMN invoice_bank_links.bank_movement_id IS 'Movement that pays it; unique, so a movement is never assigned twice.';
COMMENT ON COLUMN invoice_bank_links.linked_by IS 'User who made the link; NULL once that user is deleted.';
COMMENT ON COLUMN invoice_bank_links.linked_at IS 'When the link was made.';

CREATE INDEX invoice_bank_links_invoice_idx ON invoice_bank_links (invoice_id);
