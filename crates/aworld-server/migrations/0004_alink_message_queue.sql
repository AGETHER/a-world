-- A-LINK direct messages waiting for delivery (docs/protocol/A_LINK_V1.md, MVP-22).
-- Bounded per recipient and expired after a configurable lifetime; a row is removed when the
-- recipient's client confirms delivery with `received`.
CREATE TABLE alink_message_queue (
    seq bigserial PRIMARY KEY,
    recipient text NOT NULL,
    id uuid NOT NULL UNIQUE,
    envelope text NOT NULL,
    enqueued_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX alink_message_queue_recipient_idx ON alink_message_queue (recipient, seq);
