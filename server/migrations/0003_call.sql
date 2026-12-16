-- Voice/video calls: a fourth room permission, `call`, with a room default and a
-- per-member override like the others. Call sessions themselves are never stored.

ALTER TABLE rooms ADD COLUMN default_call INTEGER NOT NULL DEFAULT 1;
ALTER TABLE room_members ADD COLUMN can_call INTEGER NULL;
