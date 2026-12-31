-- Fee of a pocket movement: what the network or the bank keeps on the way,
-- so less money arrives than was sent. amount_cents stays what left the
-- origin. A deposit adds to the pocket only what arrived; a withdrawal takes
-- everything that was sent. Movements recorded before this have no fee.
ALTER TABLE pocket_movements
    ADD COLUMN fee_cents BIGINT NOT NULL DEFAULT 0,
    ADD CONSTRAINT pocket_movements_fee_check
        CHECK (fee_cents >= 0 AND fee_cents < abs(amount_cents));

ALTER TABLE pocket_movements
    ADD COLUMN balance_change_cents BIGINT NOT NULL GENERATED ALWAYS AS (
        CASE WHEN amount_cents > 0 THEN amount_cents - fee_cents ELSE amount_cents END
    ) STORED;

COMMENT ON COLUMN pocket_movements.amount_cents IS 'Signed cents that left the origin, fee included: deposit > 0, withdrawal < 0.';
COMMENT ON COLUMN pocket_movements.fee_cents IS 'Part of the amount lost on the way, in cents of the pocket currency.';
COMMENT ON COLUMN pocket_movements.balance_change_cents IS 'What the movement adds to the pocket balance; the balance is its sum.';
