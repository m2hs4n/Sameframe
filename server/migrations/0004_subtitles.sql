-- Subtitle tracks of library files (ARCHITECTURE §16). Every track is stored once as a
-- normalised UTF-8 WebVTT blob; uploads also keep the original bytes so they can be decoded
-- again with another text encoding. Deleting a file cascades to its tracks (the blobs on
-- disk are removed by the application, which collects their paths first).

CREATE TABLE subtitles (
    id          TEXT    PRIMARY KEY NOT NULL,
    file_id     TEXT    NOT NULL REFERENCES files (id) ON DELETE CASCADE,
    label       TEXT    NOT NULL,
    -- BCP 47 tag, NULL when unknown.
    language    TEXT,
    origin      TEXT    NOT NULL CHECK (origin IN ('embedded', 'upload', 'download')),
    -- The WebVTT blob, relative to the data dir (`media/ab/<id>.vtt`).
    vtt_path    TEXT    NOT NULL,
    -- Content hash of the WebVTT blob: the `?v=` cache key and the ETag.
    version     TEXT    NOT NULL,
    -- Uploads only: the original bytes (`media/ab/<id>.src.bin`) and the encoding used.
    source_path TEXT,
    encoding    TEXT,
    created_by  TEXT    REFERENCES users (id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL
);

CREATE INDEX subtitles_file ON subtitles (file_id);

-- `POST /downloads` with `subtitles: true` fetches the site's subtitles with the video.
ALTER TABLE downloads ADD COLUMN subtitles INTEGER NOT NULL DEFAULT 1;
