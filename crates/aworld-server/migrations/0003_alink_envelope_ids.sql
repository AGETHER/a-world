-- A-LINK v1 replay protection (docs/protocol/A_LINK_V1.md, MVP-21).
-- Accepted envelope IDs are kept long enough to cover the ±60 s timestamp window.
CREATE TABLE alink_envelope_ids (
    id uuid PRIMARY KEY,
    accepted_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX alink_envelope_ids_accepted_at_idx ON alink_envelope_ids (accepted_at);
