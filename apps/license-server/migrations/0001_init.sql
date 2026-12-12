-- Psss supporter licenses, shared by every Psss app. One row per paid subscription.
CREATE TABLE licenses (
  lid              TEXT PRIMARY KEY,           -- our id (ULID), the token's "lid"
  plan             TEXT NOT NULL,              -- plan id from PLANS
  products         TEXT NOT NULL,              -- JSON array of product ids, or ["*"]; copied from the
                                               -- plan at each payment
  seats            INTEGER NOT NULL,
  display_name     TEXT NOT NULL,              -- the token's "to"
  email            TEXT NOT NULL,              -- lower-case; never put in a token
  provider         TEXT NOT NULL,              -- stripe | polar
  customer_ref     TEXT NOT NULL,
  subscription_ref TEXT NOT NULL,
  paid_through     TEXT NOT NULL,              -- YYYY-MM-DD (UTC), moves only forward
  status           TEXT NOT NULL,              -- active | ended
  created_at       TEXT NOT NULL,
  updated_at       TEXT NOT NULL,
  UNIQUE (provider, subscription_ref)
);
CREATE INDEX licenses_email ON licenses (email);

-- Webhook events already applied, so a retried delivery is a no-op.
CREATE TABLE events (
  provider    TEXT NOT NULL,
  event_id    TEXT NOT NULL,
  received_at TEXT NOT NULL,
  PRIMARY KEY (provider, event_id)
);

-- One-time links that open the payment provider's customer portal. Only the hash is stored.
CREATE TABLE logins (
  token_hash   TEXT PRIMARY KEY,
  provider     TEXT NOT NULL,
  customer_ref TEXT NOT NULL,
  expires_at   TEXT NOT NULL
);

-- Emails sent on request (/recover, /manage), for rate limiting.
CREATE TABLE mail_log (
  id      INTEGER PRIMARY KEY AUTOINCREMENT,
  email   TEXT NOT NULL,
  kind    TEXT NOT NULL,
  sent_at TEXT NOT NULL
);
CREATE INDEX mail_log_email ON mail_log (email, sent_at);
