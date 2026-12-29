-- Production edition (PRODUCTION.md §9): e-mail addresses, guests, public room links, demo rooms,
-- per-user libraries, site settings, plans, subscriptions, orders and vouchers.
-- Existing rows keep their meaning: folders get `owner_id NULL` (the shared library).

ALTER TABLE users ADD COLUMN email TEXT NULL;
-- A guest (PRODUCTION §3.3) belongs to one room and goes with it.
ALTER TABLE users ADD COLUMN guest_room_id TEXT NULL REFERENCES rooms (id) ON DELETE CASCADE;

-- E-mail addresses are unique, compared case-insensitively.
CREATE UNIQUE INDEX users_email ON users (email COLLATE NOCASE) WHERE email IS NOT NULL;
CREATE INDEX users_guest_room ON users (guest_room_id) WHERE guest_room_id IS NOT NULL;

ALTER TABLE rooms ADD COLUMN guest_access INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rooms ADD COLUMN guest_token TEXT NULL;
ALTER TABLE rooms ADD COLUMN demo INTEGER NOT NULL DEFAULT 0;

CREATE UNIQUE INDEX rooms_guest_token ON rooms (guest_token) WHERE guest_token IS NOT NULL;

-- NULL = the shared library of a private installation.
ALTER TABLE folders ADD COLUMN owner_id TEXT NULL REFERENCES users (id) ON DELETE CASCADE;

-- Sibling names are unique per owner (case-insensitively), including at the root.
DROP INDEX folders_sibling_name;
CREATE UNIQUE INDEX folders_sibling_name
    ON folders (ifnull(owner_id, ''), ifnull(parent_id, ''), name COLLATE NOCASE);
CREATE INDEX files_owner ON files (owner_id);

-- Key/value store of JSON documents; one row, key 'site' (PRODUCTION §8).
CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE plans (
    id           TEXT    PRIMARY KEY NOT NULL,
    name         TEXT    NOT NULL,
    description  TEXT    NOT NULL DEFAULT '',
    -- JSON array of strings.
    perks        TEXT    NOT NULL DEFAULT '[]',
    -- In the currency's smallest unit; 0 = free plan.
    price_minor  INTEGER NOT NULL,
    currency     TEXT    NOT NULL,
    -- 0 = never expires.
    period_days  INTEGER NOT NULL,
    -- 0 = no storage (streaming only).
    storage_mb   INTEGER NOT NULL,
    max_viewers  INTEGER NOT NULL,
    max_rooms    INTEGER NOT NULL,
    downloads    INTEGER NOT NULL DEFAULT 0,
    calls        INTEGER NOT NULL DEFAULT 0,
    public_links INTEGER NOT NULL DEFAULT 0,
    visible      INTEGER NOT NULL DEFAULT 1,
    highlight    INTEGER NOT NULL DEFAULT 0,
    sort         INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL
);

-- One per user; a copy of the plan's limits taken when it was paid (PRODUCTION §4.2).
CREATE TABLE subscriptions (
    user_id       TEXT    PRIMARY KEY NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    plan_id       TEXT    REFERENCES plans (id) ON DELETE SET NULL,
    plan_name     TEXT    NOT NULL,
    storage_bytes INTEGER NOT NULL,
    max_viewers   INTEGER NOT NULL,
    max_rooms     INTEGER NOT NULL,
    downloads     INTEGER NOT NULL,
    calls         INTEGER NOT NULL,
    public_links  INTEGER NOT NULL,
    started_at    INTEGER NOT NULL,
    -- NULL = never expires.
    expires_at    INTEGER
) WITHOUT ROWID;

CREATE INDEX subscriptions_plan ON subscriptions (plan_id);

CREATE TABLE orders (
    id           TEXT    PRIMARY KEY NOT NULL,
    user_id      TEXT    REFERENCES users (id) ON DELETE SET NULL,
    plan_id      TEXT    REFERENCES plans (id) ON DELETE SET NULL,
    plan_name    TEXT    NOT NULL,
    amount_minor INTEGER NOT NULL,
    currency     TEXT    NOT NULL,
    period_days  INTEGER NOT NULL,
    provider     TEXT    NOT NULL
                 CHECK (provider IN ('free', 'manual', 'voucher', 'stripe', 'admin')),
    status       TEXT    NOT NULL CHECK (status IN ('pending', 'paid', 'cancelled')),
    reference    TEXT,
    note         TEXT,
    created_at   INTEGER NOT NULL,
    paid_at      INTEGER
);

CREATE INDEX orders_user ON orders (user_id, created_at);
CREATE INDEX orders_status ON orders (status);

CREATE TABLE vouchers (
    -- 16 characters without dashes, upper case.
    code        TEXT    PRIMARY KEY NOT NULL,
    plan_id     TEXT    REFERENCES plans (id) ON DELETE SET NULL,
    plan_name   TEXT    NOT NULL,
    -- NULL = the plan's period.
    period_days INTEGER,
    max_uses    INTEGER NOT NULL,
    uses        INTEGER NOT NULL DEFAULT 0,
    expires_at  INTEGER,
    note        TEXT,
    created_by  TEXT    REFERENCES users (id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE voucher_uses (
    code    TEXT    NOT NULL REFERENCES vouchers (code) ON DELETE CASCADE,
    user_id TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    used_at INTEGER NOT NULL,
    PRIMARY KEY (code, user_id)
) WITHOUT ROWID;

CREATE INDEX voucher_uses_user ON voucher_uses (user_id);
