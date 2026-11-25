ALTER TABLE email_codes DROP CONSTRAINT email_codes_purpose_check;
ALTER TABLE email_codes
    ADD CONSTRAINT email_codes_purpose_check
    CHECK (purpose IN ('verify_email', 'mfa_recovery', 'mfa_disable'));
