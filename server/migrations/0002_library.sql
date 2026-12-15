-- Media library: folders, files, resumable uploads, server-side downloads.
-- Deleting a folder cascades to its subfolders and files (the blobs on disk are removed by
-- the application, which collects their paths first). Deleting a user keeps their content.

CREATE TABLE folders (
    id         TEXT    PRIMARY KEY NOT NULL,
    parent_id  TEXT    REFERENCES folders (id) ON DELETE CASCADE,
    name       TEXT    NOT NULL,
    created_by TEXT    REFERENCES users (id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL
);

-- Sibling names are unique (case-insensitively), including at the root where parent_id is NULL.
CREATE UNIQUE INDEX folders_sibling_name ON folders (ifnull(parent_id, ''), name COLLATE NOCASE);
CREATE INDEX folders_parent ON folders (parent_id, name COLLATE NOCASE);

CREATE TABLE files (
    id           TEXT    PRIMARY KEY NOT NULL,
    folder_id    TEXT    REFERENCES folders (id) ON DELETE CASCADE,
    name         TEXT    NOT NULL,
    -- Relative to the data dir, e.g. `media/ab/abcdef….mp4`.
    storage_path TEXT    NOT NULL,
    size         INTEGER NOT NULL,
    mime         TEXT    NOT NULL,
    kind         TEXT    NOT NULL CHECK (kind IN ('video', 'audio')),
    duration     REAL,
    width        INTEGER,
    height       INTEGER,
    video_codec  TEXT,
    audio_codec  TEXT,
    container    TEXT,
    compat       TEXT    NOT NULL DEFAULT 'ok' CHECK (compat IN ('ok', 'transcode')),
    status       TEXT    NOT NULL CHECK (status IN ('processing', 'ready', 'failed')),
    error        TEXT,
    -- When the thumbnail was generated (cache-busting version); NULL = no thumbnail.
    thumb_at     INTEGER,
    owner_id     TEXT    REFERENCES users (id) ON DELETE SET NULL,
    source       TEXT    NOT NULL CHECK (source IN ('upload', 'download')),
    source_url   TEXT,
    created_at   INTEGER NOT NULL
);

CREATE INDEX files_folder ON files (folder_id, name COLLATE NOCASE);
CREATE INDEX files_name ON files (name COLLATE NOCASE);
CREATE INDEX files_processing ON files (status) WHERE status = 'processing';

CREATE TABLE uploads (
    id         TEXT    PRIMARY KEY NOT NULL,
    user_id    TEXT    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    folder_id  TEXT    REFERENCES folders (id) ON DELETE SET NULL,
    name       TEXT    NOT NULL,
    size       INTEGER NOT NULL,
    received   INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX uploads_updated_at ON uploads (updated_at);

CREATE TABLE downloads (
    id          TEXT    PRIMARY KEY NOT NULL,
    url         TEXT    NOT NULL,
    title       TEXT,
    thumbnail   TEXT,
    folder_id   TEXT    REFERENCES folders (id) ON DELETE SET NULL,
    quality     TEXT    NOT NULL,
    status      TEXT    NOT NULL CHECK (status IN ('held', 'scheduled', 'queued', 'probing',
                    'downloading', 'processing', 'completed', 'failed', 'cancelled')),
    progress    REAL    NOT NULL DEFAULT 0,
    speed       REAL,
    eta         REAL,
    error       TEXT,
    file_id     TEXT    REFERENCES files (id) ON DELETE SET NULL,
    start_at    INTEGER,
    created_by  TEXT    REFERENCES users (id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL,
    started_at  INTEGER,
    finished_at INTEGER
);

CREATE INDEX downloads_status ON downloads (status, created_at);
CREATE INDEX downloads_created_by ON downloads (created_by, created_at);
