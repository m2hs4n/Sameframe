-- Core schema: accounts, sessions, invites, rooms, memberships, queues.
-- Times are epoch milliseconds, booleans are 0/1, ids are random URL-safe strings.

CREATE TABLE users (
    id                 TEXT    PRIMARY KEY NOT NULL,
    username           TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    display_name       TEXT    NOT NULL,
    password_hash      TEXT    NOT NULL,
    role               TEXT    NOT NULL CHECK (role IN ('admin', 'user')),
    can_create_rooms   INTEGER NOT NULL DEFAULT 1,
    can_upload         INTEGER NOT NULL DEFAULT 0,
    can_download       INTEGER NOT NULL DEFAULT 0,
    can_manage_library INTEGER NOT NULL DEFAULT 0,
    disabled           INTEGER NOT NULL DEFAULT 0,
    avatar_color       TEXT    NOT NULL,
    created_at         INTEGER NOT NULL,
    last_seen_at       INTEGER
);

CREATE TABLE sessions (
    token_hash   BLOB    PRIMARY KEY NOT NULL,
    user_id      TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    user_agent   TEXT
) WITHOUT ROWID;

CREATE INDEX sessions_user_id ON sessions (user_id);
CREATE INDEX sessions_expires_at ON sessions (expires_at);

CREATE TABLE invites (
    code               TEXT    PRIMARY KEY NOT NULL,
    created_by         TEXT    REFERENCES users (id) ON DELETE SET NULL,
    can_create_rooms   INTEGER NOT NULL,
    can_upload         INTEGER NOT NULL,
    can_download       INTEGER NOT NULL,
    can_manage_library INTEGER NOT NULL,
    max_uses           INTEGER NOT NULL,
    uses               INTEGER NOT NULL DEFAULT 0,
    expires_at         INTEGER NOT NULL,
    created_at         INTEGER NOT NULL
);

CREATE TABLE rooms (
    id              TEXT    PRIMARY KEY NOT NULL,
    name            TEXT    NOT NULL,
    owner_id        TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    listed          INTEGER NOT NULL DEFAULT 0,
    locked          INTEGER NOT NULL DEFAULT 0,
    default_control INTEGER NOT NULL DEFAULT 1,
    default_queue   INTEGER NOT NULL DEFAULT 1,
    default_chat    INTEGER NOT NULL DEFAULT 1,
    autoplay_next   INTEGER NOT NULL DEFAULT 1,
    playback        TEXT,
    created_at      INTEGER NOT NULL,
    last_active_at  INTEGER NOT NULL
);

CREATE INDEX rooms_owner_id ON rooms (owner_id);
CREATE INDEX rooms_listed ON rooms (listed) WHERE listed = 1;

CREATE TABLE room_members (
    room_id      TEXT    NOT NULL REFERENCES rooms (id) ON DELETE CASCADE,
    user_id      TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role         TEXT    NOT NULL DEFAULT 'member' CHECK (role IN ('moderator', 'member')),
    can_control  INTEGER,
    can_queue    INTEGER,
    can_chat     INTEGER,
    banned       INTEGER NOT NULL DEFAULT 0,
    joined_at    INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    PRIMARY KEY (room_id, user_id)
) WITHOUT ROWID;

CREATE INDEX room_members_user ON room_members (user_id, last_seen_at);

CREATE TABLE queue_items (
    id       TEXT    PRIMARY KEY NOT NULL,
    room_id  TEXT    NOT NULL REFERENCES rooms (id) ON DELETE CASCADE,
    sort     REAL    NOT NULL,
    media    TEXT    NOT NULL,
    added_by TEXT    REFERENCES users (id) ON DELETE SET NULL,
    added_at INTEGER NOT NULL
);

CREATE INDEX queue_items_room ON queue_items (room_id, sort);
