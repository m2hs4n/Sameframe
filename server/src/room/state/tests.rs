use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::room::protocol::{MediaKind, MediaSource, PermOverridesPatch, ReportedStatus};

const T0: i64 = 1_700_000_000_000;
const OWNER: ConnId = 1;
const ALICE: ConnId = 2;
const BOB: ConnId = 3;
/// Small, so the cap is easy to reach.
const CALL_MAX: usize = 3;

fn peer_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("peer{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn user(id: &str, admin: bool) -> UserBrief {
    UserBrief {
        id: id.into(),
        name: id.to_uppercase(),
        avatar_color: "#ffffff".into(),
        is_admin: admin,
        guest: false,
    }
}

fn media(id: &str, duration: Option<f64>) -> Media {
    Media {
        id: id.into(),
        source: MediaSource::Direct,
        kind: MediaKind::Video,
        url: format!("https://x.example/{id}.mp4"),
        ref_: None,
        title: format!("Title {id}"),
        thumbnail: None,
        duration,
        added_by: user("owner", false).to_ref(),
        added_at: T0,
        subtitles: Vec::new(),
    }
}

fn new_room(settings: RoomSettings) -> RoomState {
    RoomState::new(RoomInit {
        id: "room1".into(),
        name: "Movie night".into(),
        owner_id: "owner".into(),
        settings,
        playback: Playback::idle(T0),
        queue: Vec::new(),
        roster: Vec::new(),
        chat_id_prefix: "c-".into(),
        call_max: CALL_MAX,
        new_peer_id: peer_id,
        policy: RoomPolicy::default(),
    })
}

/// Room with the owner, alice and bob connected.
fn room() -> RoomState {
    let mut r = new_room(RoomSettings::default());
    join(&mut r, OWNER, user("owner", false));
    join(&mut r, ALICE, user("alice", false));
    join(&mut r, BOB, user("bob", false));
    r
}

fn join(r: &mut RoomState, conn: ConnId, u: UserBrief) -> Vec<Effect> {
    match r.join(T0, conn, u) {
        JoinOutcome::Accepted(fx) => fx,
        JoinOutcome::Refused(_) => panic!("join refused"),
    }
}

fn cmd(r: &mut RoomState, now: i64, conn: ConnId, c: ClientCmd) -> Vec<Effect> {
    r.command(now, conn, Some(Number::from(9)), c)
}

/// Puts `m` on air through the public API (queue.add + resolution).
fn start(r: &mut RoomState, now: i64, m: Media) -> Vec<Effect> {
    let fx = cmd(
        r,
        now,
        OWNER,
        ClientCmd::QueueAdd {
            url: Some(m.url.clone()),
            file_id: None,
            mode: QueueMode::Now,
        },
    );
    assert!(matches!(fx[0], Effect::Resolve { .. }));
    r.queue_resolved(now, OWNER, None, QueueMode::Now, Ok(m))
}

fn playbacks(fx: &[Effect]) -> Vec<(Playback, Option<String>, PlaybackCause)> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Send(
                Target::All,
                ServerMsg::Playback {
                    playback,
                    by,
                    cause,
                },
            ) => Some((playback.clone(), by.clone(), *cause)),
            _ => None,
        })
        .collect()
}

fn errors(fx: &[Effect]) -> Vec<ErrorCode> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Send(_, ServerMsg::Error { code, re, .. }) => {
                assert_eq!(*re, Some(Number::from(9)), "error echoes the command id");
                Some(*code)
            }
            _ => None,
        })
        .collect()
}

fn chat_lines(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Send(_, ServerMsg::Chat { message }) => Some(message.text.clone()),
            _ => None,
        })
        .collect()
}

fn has_queue_msg(fx: &[Effect]) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::Send(Target::All, ServerMsg::Queue { .. })))
}

fn has_persist_queue(fx: &[Effect]) -> bool {
    fx.iter()
        .any(|e| matches!(e, Effect::Persist(PersistOp::Queue)))
}

fn set_override(r: &mut RoomState, target: &str, control: Option<bool>) {
    let fx = cmd(
        r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: target.into(),
            overrides: PermOverridesPatch {
                control: Some(control),
                queue: None,
                chat: None,
                call: None,
            },
        },
    );
    assert!(errors(&fx).is_empty());
}

// ------------------------------------------------------------------ presence

#[test]
fn join_sends_hello_members_and_line() {
    let mut r = new_room(RoomSettings::default());
    let fx = join(&mut r, OWNER, user("owner", false));
    let Effect::Send(
        Target::Conns(c),
        ServerMsg::Hello {
            self_,
            members,
            now,
            bans,
            ..
        },
    ) = &fx[0]
    else {
        panic!("first effect must be hello: {fx:?}")
    };
    assert_eq!(c, &vec![OWNER]);
    assert_eq!(self_.role, RoomRole::Owner);
    assert_eq!(self_.perms, Perms::ALL);
    assert_eq!(*now, T0);
    assert_eq!(members.len(), 1);
    assert!(bans.is_empty());
    assert!(matches!(
        fx[1],
        Effect::Send(Target::AllExcept(OWNER), ServerMsg::Members { .. })
    ));
    assert_eq!(chat_lines(&fx), vec!["OWNER joined"]);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Persist(PersistOp::Member { .. })))
    );

    // A second tab of the same user: no chat line, connection count 2.
    let fx = join(&mut r, 10, user("owner", false));
    assert!(chat_lines(&fx).is_empty());
    assert_eq!(r.members()[0].connections, 2);
    assert_eq!(r.online_users(), 1);
    assert_eq!(r.connection_count(), 2);
}

#[test]
fn connections_per_user_are_capped() {
    let mut r = room();
    for c in 0..MAX_CONNS_PER_USER as ConnId - 1 {
        let fx = join(&mut r, 100 + c, user("alice", false));
        assert!(!fx.iter().any(|e| matches!(e, Effect::Kick { .. })));
    }
    assert_eq!(r.conns_of("alice").len(), MAX_CONNS_PER_USER);
    // One more: the oldest (ALICE) is closed, quietly, and the count stays at the cap.
    let fx = join(&mut r, 200, user("alice", false));
    assert_eq!(
        fx[0],
        Effect::Kick {
            conns: vec![ALICE],
            reason: KickReason::TooManyConnections,
        }
    );
    assert!(chat_lines(&fx).is_empty());
    assert_eq!(r.conns_of("alice").len(), MAX_CONNS_PER_USER);
    assert!(!r.conns_of("alice").contains(&ALICE));
    let alice = r
        .members()
        .into_iter()
        .find(|m| m.user.id == "alice")
        .unwrap();
    assert_eq!(alice.connections, MAX_CONNS_PER_USER as u32);
    // The displaced socket's eventual leave is a no-op.
    assert!(r.leave(T0, ALICE).is_empty());
    // Other users are unaffected.
    assert_eq!(r.conns_of("bob"), vec![BOB]);
}

#[test]
fn leave_is_debounced() {
    let mut r = room();
    let fx = r.leave(T0, ALICE);
    assert!(chat_lines(&fx).is_empty());
    assert_eq!(r.members().len(), 2);
    assert_eq!(r.next_deadline(), Some(T0 + PRESENCE_DEBOUNCE_MS));
    // Reload within the debounce window: silent.
    let fx = match r.join(T0 + 1000, 20, user("alice", false)) {
        JoinOutcome::Accepted(fx) => fx,
        _ => panic!(),
    };
    assert!(chat_lines(&fx).is_empty());
    assert!(r.tick(T0 + 5000).is_empty());

    // Real departure: line after the window.
    r.leave(T0 + 6000, 20);
    assert!(r.tick(T0 + 7000).is_empty());
    let fx = r.tick(T0 + 6000 + PRESENCE_DEBOUNCE_MS);
    assert_eq!(chat_lines(&fx), vec!["ALICE left"]);
    assert_eq!(r.next_deadline(), None);
    // Unknown connections are ignored.
    assert!(r.leave(T0, 999).is_empty());
}

#[test]
fn members_ordered_by_role() {
    let mut r = room();
    cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberRole {
            user_id: "bob".into(),
            role: AssignableRole::Moderator,
        },
    );
    let ids: Vec<String> = r.members().into_iter().map(|m| m.user.id).collect();
    assert_eq!(ids, vec!["owner", "bob", "alice"]);
}

#[test]
fn status_broadcasts_changes_only() {
    let mut r = room();
    let st = ClientCmd::Status {
        status: ReportedStatus::Buffering,
    };
    let fx = cmd(&mut r, T0, ALICE, st.clone());
    assert!(matches!(
        &fx[0],
        Effect::Send(Target::All, ServerMsg::Status { user_id, status: MemberStatus::Buffering }) if user_id == "alice"
    ));
    assert!(cmd(&mut r, T0, ALICE, st).is_empty());
}

#[test]
fn disconnect_coalesces_member_updates() {
    let mut r = room();
    join(&mut r, 11, user("alice", false));
    let conns = r.conns_of("alice");
    assert_eq!(conns, vec![ALICE, 11]);
    let fx = r.disconnect(T0, &conns);
    let members_msgs = fx
        .iter()
        .filter(|e| matches!(e, Effect::Send(_, ServerMsg::Members { .. })))
        .count();
    assert_eq!(members_msgs, 1);
    assert_eq!(r.online_users(), 2);
}

// ------------------------------------------------------------------ playback

#[test]
fn start_media_uses_lead_in() {
    let mut r = room();
    let fx = start(&mut r, T0, media("m1", Some(100.0)));
    let pb = playbacks(&fx);
    assert_eq!(pb.len(), 1);
    let (p, by, cause) = &pb[0];
    assert_eq!(*cause, PlaybackCause::Media);
    assert_eq!(by.as_deref(), Some("owner"));
    assert!(p.playing);
    assert_eq!(p.position, 0.0);
    assert_eq!(p.rate, 1.0);
    assert_eq!(p.at, T0 + START_LEAD_MS);
    assert_eq!(p.seq, 1);
    assert_eq!(chat_lines(&fx), vec!["OWNER started Title m1"]);
    // Expected position is negative during the lead-in.
    assert!(r.expected(T0) < 0.0);
    assert!((r.expected(T0 + START_LEAD_MS + 2000) - 2.0).abs() < 1e-9);
}

#[test]
fn play_pause_seek_rate() {
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    let t = T0 + START_LEAD_MS + 10_000; // expected = 10 s

    let fx = cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Pause {
            position: 10.0,
            seq: 1,
        },
    );
    let (p, by, cause) = &playbacks(&fx)[0];
    assert_eq!(
        (*cause, by.as_deref()),
        (PlaybackCause::Pause, Some("alice"))
    );
    assert!(!p.playing);
    assert_eq!((p.position, p.at, p.seq), (10.0, t, 2));

    let fx = cmd(
        &mut r,
        t + 500,
        BOB,
        ClientCmd::Seek {
            position: 42.0,
            seq: 2,
        },
    );
    let (p, _, cause) = &playbacks(&fx)[0];
    assert_eq!(*cause, PlaybackCause::Seek);
    assert!(!p.playing, "seek keeps the play state");
    assert_eq!((p.position, p.at, p.seq), (42.0, t + 500, 3));

    let fx = cmd(
        &mut r,
        t + 1000,
        ALICE,
        ClientCmd::Play {
            position: 42.0,
            seq: 3,
        },
    );
    let (p, _, cause) = &playbacks(&fx)[0];
    assert_eq!(*cause, PlaybackCause::Play);
    assert!(p.playing);
    assert_eq!((p.position, p.at, p.seq), (42.0, t + 1000, 4));

    // Rate re-bases position at the current expected time.
    let fx = cmd(
        &mut r,
        t + 3000,
        ALICE,
        ClientCmd::Rate { rate: 2.0, seq: 4 },
    );
    let (p, _, cause) = &playbacks(&fx)[0];
    assert_eq!(*cause, PlaybackCause::Rate);
    assert!((p.position - 44.0).abs() < 1e-9);
    assert_eq!((p.rate, p.at, p.seq), (2.0, t + 3000, 5));
    assert!((r.expected(t + 4000) - 46.0).abs() < 1e-9);
    // Same rate again → dropped.
    assert!(
        cmd(
            &mut r,
            t + 3000,
            ALICE,
            ClientCmd::Rate { rate: 2.0, seq: 5 }
        )
        .is_empty()
    );
    // Out of range → bad_request.
    let fx = cmd(&mut r, t, ALICE, ClientCmd::Rate { rate: 5.0, seq: 5 });
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
    let fx = cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Seek {
            position: f64::NAN,
            seq: 5,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
}

#[test]
fn dedupe_rules() {
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    let t = T0 + START_LEAD_MS + 10_000; // playing, expected = 10

    // play while playing near the expected position → dropped; far → accepted.
    assert!(
        cmd(
            &mut r,
            t,
            ALICE,
            ClientCmd::Play {
                position: 10.9,
                seq: 1
            }
        )
        .is_empty()
    );
    // During the lead-in a play at 0 is a no-op too (expected clamps to 0).
    assert!(
        cmd(
            &mut r,
            T0,
            ALICE,
            ClientCmd::Play {
                position: 0.0,
                seq: 1
            }
        )
        .is_empty()
    );
    // seek within 0.5 s of expected → dropped.
    assert!(
        cmd(
            &mut r,
            t,
            ALICE,
            ClientCmd::Seek {
                position: 10.4,
                seq: 1
            }
        )
        .is_empty()
    );
    assert_eq!(r.playback().seq, 1);
    let fx = cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Play {
            position: 12.0,
            seq: 1,
        },
    );
    assert_eq!(playbacks(&fx).len(), 1);

    // pause, then pause again at nearly the same position → dropped.
    cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Pause {
            position: 12.0,
            seq: 2,
        },
    );
    assert!(
        cmd(
            &mut r,
            t + 5000,
            BOB,
            ClientCmd::Pause {
                position: 12.4,
                seq: 3
            }
        )
        .is_empty()
    );
    // …but a pause that moves the position is accepted.
    let fx = cmd(
        &mut r,
        t + 5000,
        BOB,
        ClientCmd::Pause {
            position: 20.0,
            seq: 3,
        },
    );
    assert_eq!(playbacks(&fx)[0].0.position, 20.0);
}

#[test]
fn stale_seq_and_no_media_are_dropped_silently() {
    let mut r = room();
    assert!(
        cmd(
            &mut r,
            T0,
            ALICE,
            ClientCmd::Play {
                position: 0.0,
                seq: 0
            }
        )
        .is_empty()
    );
    start(&mut r, T0, media("m1", None));
    let t = T0 + 20_000;
    cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Pause {
            position: 5.0,
            seq: 1,
        },
    );
    // Bob still holds seq 1 → his seek loses.
    assert!(
        cmd(
            &mut r,
            t,
            BOB,
            ClientCmd::Seek {
                position: 50.0,
                seq: 1
            }
        )
        .is_empty()
    );
    assert_eq!(r.playback().position, 5.0);
    // A newer client seq than the server's is fine.
    assert_eq!(
        playbacks(&cmd(
            &mut r,
            t,
            BOB,
            ClientCmd::Seek {
                position: 50.0,
                seq: 7
            }
        ))
        .len(),
        1
    );
}

/// Seek from `conn` carrying `seq`; returns the number of `playback` broadcasts (0 or 1).
fn seek(r: &mut RoomState, now: i64, conn: ConnId, position: f64, seq: u64) -> usize {
    let fx = cmd(r, now, conn, ClientCmd::Seek { position, seq });
    assert!(errors(&fx).is_empty());
    playbacks(&fx).len()
}

#[test]
fn own_rapid_commands_are_not_stale() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    let t = T0 + 20_000;
    // Three seeks within one round-trip, all carrying the seq alice last saw.
    for pos in [30.0, 40.0, 50.0] {
        assert_eq!(seek(&mut r, t, ALICE, pos, 1), 1, "seek to {pos}");
    }
    // The normal dedupe rules still apply.
    assert_eq!(seek(&mut r, t, ALICE, 50.2, 1), 0);
    // Other kinds of her own commands too.
    let fx = cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Pause {
            position: 50.0,
            seq: 1,
        },
    );
    assert_eq!(playbacks(&fx).len(), 1);
    let p = r.playback();
    assert_eq!((p.position, p.playing, p.seq), (50.0, false, 5));
}

#[test]
fn another_users_change_makes_older_seq_stale() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    let t = T0 + 20_000;
    assert_eq!(seek(&mut r, t, ALICE, 30.0, 1), 1);
    // Bob had not seen alice's seek → dropped.
    assert_eq!(seek(&mut r, t, BOB, 60.0, 1), 0);
    assert_eq!(r.playback().position, 30.0);
    // Once he has seen it, his command applies.
    assert_eq!(seek(&mut r, t, BOB, 60.0, 2), 1);
    assert_eq!((r.playback().position, r.playback().seq), (60.0, 3));
    // And now alice's pre-bob seq is stale, even though her own seek is in between.
    assert_eq!(seek(&mut r, t, ALICE, 10.0, 1), 0);
    assert_eq!(seek(&mut r, t, ALICE, 10.0, 2), 0);
    assert_eq!(seek(&mut r, t, ALICE, 10.0, 3), 1);
}

#[test]
fn media_change_is_a_barrier_even_for_its_author() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    let t = T0 + 20_000;
    assert_eq!(seek(&mut r, t, OWNER, 30.0, 1), 1);
    start(&mut r, t, media("m2", Some(100.0)));
    assert_eq!(r.playback().seq, 3);
    let t = t + 20_000;
    assert_eq!(seek(&mut r, t, OWNER, 70.0, 2), 0);
    assert_eq!(seek(&mut r, t, OWNER, 70.0, 1), 0);
    assert_eq!(r.playback().seq, 3);
    assert_eq!(seek(&mut r, t, OWNER, 70.0, 3), 1);

    // End of media (parked, no autoplay target) is a barrier too.
    cmd(&mut r, t, OWNER, ClientCmd::QueueClear);
    let fx = r.tick(t + 1_000_000);
    assert_eq!(playbacks(&fx)[0].2, PlaybackCause::Ended);
    assert_eq!(seek(&mut r, t + 1_000_000, OWNER, 20.0, 4), 0);
    assert_eq!(seek(&mut r, t + 1_000_000, OWNER, 20.0, 5), 1);
}

#[test]
fn meta_bumps_never_make_commands_stale() {
    let meta = |r: &mut RoomState| {
        let fx = cmd(
            r,
            T0 + 100,
            BOB,
            ClientCmd::Meta {
                media_id: "m1".into(),
                duration: Some(600.0),
                title: None,
            },
        );
        assert_eq!(playbacks(&fx).len(), 1);
    };

    // Between two of alice's own commands.
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    let t = T0 + 20_000;
    assert_eq!(seek(&mut r, t, ALICE, 30.0, 1), 1);
    meta(&mut r);
    assert_eq!(seek(&mut r, t, ALICE, 40.0, 1), 1);
    assert_eq!((r.playback().position, r.playback().seq), (40.0, 4));

    // Bob carrying the pre-meta seq with no other change in between.
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    meta(&mut r);
    assert_eq!(seek(&mut r, t, BOB, 40.0, 1), 1);
    assert_eq!((r.playback().position, r.playback().seq), (40.0, 3));
}

#[test]
fn seq_older_than_history_window_is_stale() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    let t = T0 + 20_000;
    // 65 own seeks: the start (seq 1) and the first seek (seq 2) fall out of the window.
    for i in 0..=SEQ_HISTORY {
        let pos = if i % 2 == 0 { 10.0 } else { 20.0 };
        assert_eq!(seek(&mut r, t, ALICE, pos, 1), 1, "seek {i}");
    }
    assert_eq!(r.playback().seq, 1 + SEQ_HISTORY as u64 + 1);
    // Everything after seq 1 is no longer fully remembered → stale.
    assert_eq!(seek(&mut r, t, ALICE, 50.0, 1), 0);
    // Everything after seq 2 is remembered and hers → current.
    assert_eq!(seek(&mut r, t, ALICE, 50.0, 2), 1);
}

#[test]
fn seq_ahead_of_server_is_current() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    let t = T0 + 20_000;
    assert_eq!(seek(&mut r, t, BOB, 40.0, 99), 1);
    assert_eq!(r.playback().seq, 2);
    assert_eq!(seek(&mut r, t, ALICE, 60.0, u64::MAX), 1);
}

#[test]
fn restored_seq_acts_as_barrier() {
    let mut r = RoomState::new(RoomInit {
        id: "room1".into(),
        name: "Movie night".into(),
        owner_id: "owner".into(),
        settings: RoomSettings::default(),
        playback: Playback {
            media: Some(media("m1", Some(100.0))),
            playing: false,
            position: 5.0,
            rate: 1.0,
            at: T0,
            seq: 10,
        },
        queue: Vec::new(),
        roster: Vec::new(),
        chat_id_prefix: "c-".into(),
        call_max: CALL_MAX,
        new_peer_id: peer_id,
        policy: RoomPolicy::default(),
    });
    join(&mut r, ALICE, user("alice", false));
    assert_eq!(seek(&mut r, T0, ALICE, 30.0, 9), 0);
    assert_eq!(seek(&mut r, T0, ALICE, 30.0, 10), 1);
    assert_eq!(seek(&mut r, T0, ALICE, 40.0, 10), 1);
    assert_eq!((r.playback().position, r.playback().seq), (40.0, 12));
}

#[test]
fn positions_are_clamped_to_duration() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(60.0)));
    let fx = cmd(
        &mut r,
        T0 + 5000,
        ALICE,
        ClientCmd::Seek {
            position: 600.0,
            seq: 1,
        },
    );
    assert_eq!(playbacks(&fx)[0].0.position, 60.0);
    let fx = cmd(
        &mut r,
        T0 + 5000,
        ALICE,
        ClientCmd::Seek {
            position: -4.0,
            seq: 2,
        },
    );
    assert_eq!(playbacks(&fx)[0].0.position, 0.0);
}

#[test]
fn control_permission() {
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    set_override(&mut r, "alice", Some(false));
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::Pause {
            position: 1.0,
            seq: 1,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
    // Room default off: bob loses control, alice explicitly granted keeps it.
    set_override(&mut r, "alice", Some(true));
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::RoomUpdate {
            name: None,
            settings: Some(RoomSettingsPatch {
                default_control: Some(false),
                ..Default::default()
            }),
        },
    );
    // Only bob's effective perms changed → only bob gets `self`.
    let selfs: Vec<&Target> = fx
        .iter()
        .filter_map(|e| match e {
            Effect::Send(t, ServerMsg::SelfChanged { .. }) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(selfs, vec![&Target::Conns(vec![BOB])]);
    let fx = cmd(
        &mut r,
        T0,
        BOB,
        ClientCmd::Seek {
            position: 30.0,
            seq: 1,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::Seek {
            position: 30.0,
            seq: 1,
        },
    );
    assert!(errors(&fx).is_empty());
    // Clearing the override falls back to the room default.
    set_override(&mut r, "alice", None);
    assert!(!r.perms_of("alice").control);
    // Moderators always have control.
    cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberRole {
            user_id: "bob".into(),
            role: AssignableRole::Moderator,
        },
    );
    assert_eq!(r.perms_of("bob"), Perms::ALL);
}

#[test]
fn admins_have_everything() {
    let mut r = room();
    join(&mut r, 50, user("root", true));
    assert_eq!(r.perms_of("root"), Perms::ALL);
    let m = r
        .members()
        .into_iter()
        .find(|m| m.user.id == "root")
        .unwrap();
    assert!(m.is_admin);
    assert_eq!(m.role, RoomRole::Member);
}

// ------------------------------------------------------------------ meta / ended

#[test]
fn meta_sets_unknown_duration_once() {
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    let before = r.playback().clone();
    let fx = cmd(
        &mut r,
        T0 + 100,
        BOB,
        ClientCmd::Meta {
            media_id: "m1".into(),
            duration: Some(90.0),
            title: None,
        },
    );
    let (p, by, cause) = &playbacks(&fx)[0];
    assert_eq!((*cause, by.clone()), (PlaybackCause::Media, None));
    assert_eq!(p.seq, before.seq + 1);
    assert_eq!(
        (p.position, p.at, p.playing),
        (before.position, before.at, before.playing)
    );
    assert_eq!(p.media.as_ref().unwrap().duration, Some(90.0));
    // Known now → ignored; wrong id → ignored; invalid → bad_request.
    assert!(
        cmd(
            &mut r,
            T0,
            BOB,
            ClientCmd::Meta {
                media_id: "m1".into(),
                duration: Some(91.0),
                title: None
            }
        )
        .is_empty()
    );
    assert!(
        cmd(
            &mut r,
            T0,
            BOB,
            ClientCmd::Meta {
                media_id: "zz".into(),
                duration: Some(91.0),
                title: None
            }
        )
        .is_empty()
    );
    let fx = cmd(
        &mut r,
        T0,
        BOB,
        ClientCmd::Meta {
            media_id: "m1".into(),
            duration: Some(-1.0),
            title: None,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
}

fn yt(id: &str, title: &str) -> Media {
    Media {
        source: MediaSource::Youtube,
        url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into(),
        ref_: Some("dQw4w9WgXcQ".into()),
        title: title.into(),
        thumbnail: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".into()),
        ..media(id, None)
    }
}

fn meta(
    r: &mut RoomState,
    media_id: &str,
    duration: Option<f64>,
    title: Option<&str>,
) -> Vec<Effect> {
    cmd(
        r,
        T0 + 100,
        BOB,
        ClientCmd::Meta {
            media_id: media_id.into(),
            duration,
            title: title.map(str::to_owned),
        },
    )
}

#[test]
fn meta_title_replaces_youtube_placeholder_once() {
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    let before = r.playback().clone();
    let fx = meta(&mut r, "m1", None, Some("  Never Gonna\nGive You Up  "));
    let (p, by, cause) = &playbacks(&fx)[0];
    assert_eq!((*cause, by.clone()), (PlaybackCause::Media, None));
    assert_eq!(p.seq, before.seq + 1);
    assert_eq!(
        (p.position, p.at, p.playing),
        (before.position, before.at, before.playing)
    );
    let m = p.media.as_ref().unwrap();
    assert_eq!(
        (m.id.as_str(), m.title.as_str()),
        ("m1", "Never Gonna Give You Up")
    );
    assert_eq!(m.duration, None);
    // The stored media (what is persisted and shown) carries it too.
    assert_eq!(
        r.resume_snapshot(T0).media.unwrap().title,
        "Never Gonna Give You Up"
    );
    // First report wins.
    assert!(meta(&mut r, "m1", None, Some("Something else")).is_empty());
    assert_eq!(r.playback().seq, before.seq + 1);
}

#[test]
fn meta_title_ignored_unless_current_youtube_placeholder() {
    // Not YouTube, even with the placeholder text.
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    assert!(meta(&mut r, "m1", None, Some("Real")).is_empty());
    let mut r = room();
    let mut m = media("m1", None);
    m.title = YOUTUBE_PLACEHOLDER_TITLE.into();
    start(&mut r, T0, m);
    assert!(meta(&mut r, "m1", None, Some("Real")).is_empty());
    assert_eq!(
        r.playback().media.as_ref().unwrap().title,
        YOUTUBE_PLACEHOLDER_TITLE
    );
    // YouTube whose oEmbed title is already real.
    let mut r = room();
    start(&mut r, T0, yt("m1", "From oEmbed"));
    assert!(meta(&mut r, "m1", None, Some("Real")).is_empty());
    assert_eq!(r.playback().media.as_ref().unwrap().title, "From oEmbed");
    // Not the current media (e.g. a queued item or a stale client).
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    assert!(meta(&mut r, "m2", None, Some("Real")).is_empty());
    // Nothing playing.
    let mut r = room();
    assert!(meta(&mut r, "m1", None, Some("Real")).is_empty());
    // Empty after cleaning → ignored, no error.
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    assert!(meta(&mut r, "m1", None, Some(" \n\t\u{0} ")).is_empty());
    assert_eq!(
        r.playback().media.as_ref().unwrap().title,
        YOUTUBE_PLACEHOLDER_TITLE
    );
}

#[test]
fn meta_title_is_cleaned_and_truncated() {
    assert_eq!(
        clean_title("a\r\n\u{7}b\t\tc  d").as_deref(),
        Some("a b c d")
    );
    assert_eq!(clean_title(" \n "), None);
    assert_eq!(clean_title(""), None);
    // 200 characters on a char boundary, multi-byte included.
    let long = "é".repeat(150) + &"日本".repeat(100);
    let t = clean_title(&long).unwrap();
    assert_eq!(t.chars().count(), MEDIA_TITLE_MAX_CHARS);
    assert_eq!(t, "é".repeat(150) + &"日本".repeat(25));
    let emoji = "\u{1F600}".repeat(250);
    assert_eq!(clean_title(&emoji).unwrap(), "\u{1F600}".repeat(200));
    // A gap at the cut never leaves a trailing space.
    let t = clean_title(&format!("{} b", "a".repeat(199))).unwrap();
    assert_eq!(t, "a".repeat(199));
    let t = clean_title(&format!("{} b", "a".repeat(198))).unwrap();
    assert_eq!(t, format!("{} b", "a".repeat(198)));

    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    let fx = meta(&mut r, "m1", None, Some(&"界".repeat(500)));
    let title = playbacks(&fx)[0].0.media.clone().unwrap().title;
    assert_eq!(title, "界".repeat(200));
}

#[test]
fn meta_needs_duration_or_title() {
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    let seq = r.playback().seq;
    assert_eq!(
        errors(&meta(&mut r, "m1", None, None)),
        vec![ErrorCode::BadRequest]
    );
    // Even for a media id that is not current.
    assert_eq!(
        errors(&meta(&mut r, "zz", None, None)),
        vec![ErrorCode::BadRequest]
    );
    // An invalid duration refuses the whole message, title included.
    let fx = meta(&mut r, "m1", Some(f64::NAN), Some("Real"));
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
    assert_eq!(
        r.playback().media.as_ref().unwrap().title,
        YOUTUBE_PLACEHOLDER_TITLE
    );
    assert_eq!(r.playback().seq, seq);
}

#[test]
fn meta_duration_only_and_both_fields() {
    // Duration alone on YouTube media leaves the placeholder for a later title.
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    let seq = r.playback().seq;
    let fx = meta(&mut r, "m1", Some(212.0), None);
    let m = playbacks(&fx)[0].0.media.clone().unwrap();
    assert_eq!(
        (m.duration, m.title.as_str()),
        (Some(212.0), YOUTUBE_PLACEHOLDER_TITLE)
    );
    let fx = meta(&mut r, "m1", Some(300.0), Some("Real"));
    let m = playbacks(&fx)[0].0.media.clone().unwrap();
    assert_eq!((m.duration, m.title.as_str()), (Some(212.0), "Real"));
    assert_eq!(r.playback().seq, seq + 2);

    // Both at once: one broadcast, one seq bump.
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    let seq = r.playback().seq;
    let fx = meta(&mut r, "m1", Some(212.0), Some("Real"));
    assert_eq!(playbacks(&fx).len(), 1);
    let m = playbacks(&fx)[0].0.media.clone().unwrap();
    assert_eq!((m.duration, m.title.as_str()), (Some(212.0), "Real"));
    assert_eq!(r.playback().seq, seq + 1);
    // Both already known → nothing.
    assert!(meta(&mut r, "m1", Some(1.0), Some("Other")).is_empty());

    // A title for non-YouTube media does not block its duration.
    let mut r = room();
    start(&mut r, T0, media("m1", None));
    let fx = meta(&mut r, "m1", Some(90.0), Some("Ignored"));
    let m = playbacks(&fx)[0].0.media.clone().unwrap();
    assert_eq!((m.duration, m.title.as_str()), (Some(90.0), "Title m1"));
}

fn queue_url(r: &mut RoomState, now: i64, m: Media, mode: QueueMode) -> Vec<Effect> {
    let fx = cmd(
        r,
        now,
        ALICE,
        ClientCmd::QueueAdd {
            url: Some(m.url.clone()),
            file_id: None,
            mode,
        },
    );
    assert!(errors(&fx).is_empty(), "{fx:?}");
    r.queue_resolved(now, ALICE, None, mode, Ok(m))
}

#[test]
fn ended_advances_with_autoplay() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    queue_url(&mut r, T0, media("m2", Some(50.0)), QueueMode::Last);
    let playing_from = T0 + START_LEAD_MS;

    // Wrong id and too early → ignored.
    assert!(
        cmd(
            &mut r,
            playing_from + 99_000,
            BOB,
            ClientCmd::Ended {
                media_id: "m2".into()
            }
        )
        .is_empty()
    );
    assert!(
        cmd(
            &mut r,
            playing_from + 50_000,
            BOB,
            ClientCmd::Ended {
                media_id: "m1".into()
            }
        )
        .is_empty()
    );

    let t = playing_from + 98_000; // within 3 s of the end
    let fx = cmd(
        &mut r,
        t,
        BOB,
        ClientCmd::Ended {
            media_id: "m1".into(),
        },
    );
    let (p, by, cause) = &playbacks(&fx)[0];
    assert_eq!((*cause, by.clone()), (PlaybackCause::Ended, None));
    assert_eq!(p.media.as_ref().unwrap().id, "m2");
    assert_eq!(p.at, t + START_LEAD_MS);
    assert!(has_queue_msg(&fx) && has_persist_queue(&fx));
    assert!(r.queue().is_empty());
    // A late report for the old media is ignored (first writer wins).
    assert!(
        cmd(
            &mut r,
            t,
            ALICE,
            ClientCmd::Ended {
                media_id: "m1".into()
            }
        )
        .is_empty()
    );
}

#[test]
fn ended_parks_without_autoplay_and_idle_add_starts() {
    let mut r = new_room(RoomSettings {
        autoplay_next: false,
        ..Default::default()
    });
    join(&mut r, OWNER, user("owner", false));
    join(&mut r, ALICE, user("alice", false));
    start(&mut r, T0, media("m1", Some(10.0)));
    let t = T0 + START_LEAD_MS + 10_500;
    let fx = cmd(
        &mut r,
        t,
        ALICE,
        ClientCmd::Ended {
            media_id: "m1".into(),
        },
    );
    let (p, _, cause) = &playbacks(&fx)[0];
    assert_eq!(*cause, PlaybackCause::Ended);
    assert!(!p.playing);
    assert_eq!(p.position, 10.0);
    assert!(
        cmd(
            &mut r,
            t,
            ALICE,
            ClientCmd::Ended {
                media_id: "m1".into()
            }
        )
        .is_empty()
    );
    assert_eq!(r.next_deadline(), None);

    // Finished and nothing queued counts as idle: a "last" add starts right away.
    let fx = queue_url(&mut r, t + 10, media("m2", None), QueueMode::Last);
    assert_eq!(playbacks(&fx)[0].0.media.as_ref().unwrap().id, "m2");
}

#[test]
fn server_end_timer_advances() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(20.0)));
    queue_url(&mut r, T0, media("m2", None), QueueMode::Last);
    let deadline = T0 + START_LEAD_MS + 20_000 + END_GRACE_MS;
    assert_eq!(r.next_deadline(), Some(deadline));
    assert!(playbacks(&r.tick(deadline - 1)).is_empty());
    let fx = r.tick(deadline);
    let (p, by, cause) = &playbacks(&fx)[0];
    assert_eq!((*cause, by.clone()), (PlaybackCause::Ended, None));
    assert_eq!(p.media.as_ref().unwrap().id, "m2");
    // Unknown duration → no timer.
    assert_eq!(r.next_deadline(), None);

    // Pausing disarms the timer; rate changes rescale it.
    let mut r = room();
    start(&mut r, T0, media("m1", Some(20.0)));
    let t = T0 + START_LEAD_MS;
    cmd(&mut r, t, OWNER, ClientCmd::Rate { rate: 2.0, seq: 1 });
    assert_eq!(r.next_deadline(), Some(t + 10_000 + END_GRACE_MS));
    cmd(
        &mut r,
        t + 1000,
        OWNER,
        ClientCmd::Pause {
            position: 2.0,
            seq: 2,
        },
    );
    assert_eq!(r.next_deadline(), None);
}

// ------------------------------------------------------------------ queue

#[test]
fn queue_add_modes() {
    let mut r = room();
    // Idle room: the first item starts immediately, whatever the mode.
    let fx = queue_url(&mut r, T0, media("m1", None), QueueMode::Last);
    assert_eq!(playbacks(&fx)[0].2, PlaybackCause::Media);
    assert!(!has_queue_msg(&fx));

    let fx = queue_url(&mut r, T0, media("m2", None), QueueMode::Last);
    assert!(playbacks(&fx).is_empty());
    assert!(has_queue_msg(&fx) && has_persist_queue(&fx));
    assert_eq!(chat_lines(&fx), vec!["ALICE queued Title m2"]);
    queue_url(&mut r, T0, media("m3", None), QueueMode::Next);
    let ids: Vec<&str> = r.queue().iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["m3", "m2"]);

    // "now" replaces the current media and leaves the queue alone.
    let fx = queue_url(&mut r, T0 + 10, media("m4", None), QueueMode::Now);
    assert_eq!(playbacks(&fx)[0].0.media.as_ref().unwrap().id, "m4");
    assert_eq!(r.queue().len(), 2);
}

#[test]
fn queue_add_validation_and_permission() {
    let mut r = room();
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueAdd {
            url: Some("https://a".into()),
            file_id: Some("f".into()),
            mode: QueueMode::Last,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueAdd {
            url: None,
            file_id: Some("f1".into()),
            mode: QueueMode::Next,
        },
    );
    let Effect::Resolve {
        request,
        mode,
        user,
        ..
    } = &fx[0]
    else {
        panic!()
    };
    assert_eq!(request, &MediaRequest::File("f1".into()));
    assert_eq!(*mode, QueueMode::Next);
    assert_eq!(user.id, "alice");

    // Resolution failures are reported to the sender.
    let fx = r.queue_resolved(
        T0,
        ALICE,
        Some(Number::from(9)),
        QueueMode::Last,
        Err(CmdError::new(ErrorCode::NotFound, "gone")),
    );
    assert_eq!(errors(&fx), vec![ErrorCode::NotFound]);

    // Permission revoked while resolving → refused.
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: "alice".into(),
            overrides: PermOverridesPatch {
                control: None,
                queue: Some(Some(false)),
                chat: None,
                call: None,
            },
        },
    );
    assert!(errors(&fx).is_empty());
    let fx = r.queue_resolved(
        T0,
        ALICE,
        Some(Number::from(9)),
        QueueMode::Last,
        Ok(media("x", None)),
    );
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
    let fx = cmd(&mut r, T0, ALICE, ClientCmd::QueueClear);
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
}

#[test]
fn queue_cap() {
    let mut r = room();
    start(&mut r, T0, media("now", None));
    for i in 0..QUEUE_CAP {
        r.queue.push(media(&format!("q{i}"), None));
    }
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueAdd {
            url: Some("https://x.example/a.mp4".into()),
            file_id: None,
            mode: QueueMode::Last,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
    // "now" does not grow the queue, so it is still allowed.
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueAdd {
            url: Some("https://x.example/a.mp4".into()),
            file_id: None,
            mode: QueueMode::Now,
        },
    );
    assert!(matches!(fx[0], Effect::Resolve { .. }));
}

#[test]
fn queue_remove_move_play_next_clear_stop() {
    let mut r = room();
    start(&mut r, T0, media("m0", None));
    for id in ["a", "b", "c"] {
        queue_url(&mut r, T0, media(id, None), QueueMode::Last);
    }
    let ids = |r: &RoomState| r.queue().iter().map(|m| m.id.clone()).collect::<Vec<_>>();

    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueMove {
            item_id: "c".into(),
            to_index: 0,
        },
    );
    assert!(has_queue_msg(&fx) && has_persist_queue(&fx));
    assert_eq!(ids(&r), vec!["c", "a", "b"]);
    cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueMove {
            item_id: "c".into(),
            to_index: 99,
        },
    );
    assert_eq!(ids(&r), vec!["a", "b", "c"]);
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueRemove {
            item_id: "zz".into(),
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::NotFound]);
    cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::QueueRemove {
            item_id: "b".into(),
        },
    );
    assert_eq!(ids(&r), vec!["a", "c"]);

    let fx = cmd(
        &mut r,
        T0 + 1,
        ALICE,
        ClientCmd::QueuePlay {
            item_id: "c".into(),
        },
    );
    let (p, _, cause) = &playbacks(&fx)[0];
    assert_eq!(
        (cause, p.media.as_ref().unwrap().id.as_str()),
        (&PlaybackCause::Media, "c")
    );
    assert_eq!(ids(&r), vec!["a"]);

    let fx = cmd(&mut r, T0 + 2, ALICE, ClientCmd::QueueNext);
    assert_eq!(playbacks(&fx)[0].0.media.as_ref().unwrap().id, "a");
    assert_eq!(chat_lines(&fx), vec!["ALICE skipped Title c"]);
    // Queue empty: next stops.
    let fx = cmd(&mut r, T0 + 3, ALICE, ClientCmd::QueueNext);
    let (p, _, cause) = &playbacks(&fx)[0];
    assert_eq!(*cause, PlaybackCause::Stop);
    assert!(p.media.is_none() && !p.playing);
    // Nothing playing and nothing queued: no-op.
    assert!(cmd(&mut r, T0 + 4, ALICE, ClientCmd::QueueNext).is_empty());

    queue_url(&mut r, T0, media("x", None), QueueMode::Last); // starts (idle)
    queue_url(&mut r, T0, media("y", None), QueueMode::Last);
    let fx = cmd(&mut r, T0, ALICE, ClientCmd::QueueClear);
    assert!(has_queue_msg(&fx));
    assert!(r.queue().is_empty());
    let fx = cmd(&mut r, T0 + 5, ALICE, ClientCmd::Stop);
    assert_eq!(playbacks(&fx)[0].2, PlaybackCause::Stop);
    assert!(cmd(&mut r, T0 + 6, ALICE, ClientCmd::Stop).is_empty());
}

// ------------------------------------------------------------------ chat

#[test]
fn chat_rules() {
    let mut r = room();
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::Chat {
            text: "  hello  ".into(),
        },
    );
    let Effect::Send(Target::All, ServerMsg::Chat { message }) = &fx[0] else {
        panic!()
    };
    assert_eq!(message.text, "hello");
    assert_eq!(message.kind, ChatKind::User);
    assert_eq!(message.user.as_ref().unwrap().id, "alice");
    assert!(message.id.starts_with("c-"));

    let fx = cmd(&mut r, T0, ALICE, ClientCmd::Chat { text: "   ".into() });
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::Chat {
            text: "x".repeat(2001),
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);

    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: "alice".into(),
            overrides: PermOverridesPatch {
                control: None,
                queue: None,
                chat: Some(Some(false)),
                call: None,
            },
        },
    );
    assert!(errors(&fx).is_empty());
    let fx = cmd(&mut r, T0, ALICE, ClientCmd::Chat { text: "hi".into() });
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);

    for i in 0..150 {
        cmd(
            &mut r,
            T0,
            BOB,
            ClientCmd::Chat {
                text: format!("m{i}"),
            },
        );
    }
    let ServerMsg::Hello { chat, .. } = r.hello("bob", T0) else {
        panic!()
    };
    assert_eq!(chat.len(), CHAT_HISTORY);
    assert_eq!(chat.last().unwrap().text, "m149");
}

// ------------------------------------------------------------------ moderation

fn kick(r: &mut RoomState, actor: ConnId, target: &str) -> Vec<Effect> {
    cmd(
        r,
        T0,
        actor,
        ClientCmd::MemberKick {
            user_id: target.into(),
        },
    )
}

#[test]
fn kick_removes_all_connections() {
    let mut r = room();
    join(&mut r, 12, user("bob", false));
    let fx = kick(&mut r, OWNER, "bob");
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Kick { conns, reason: KickReason::Kick } if conns == &vec![BOB, 12]
    )));
    assert_eq!(chat_lines(&fx), vec!["BOB was kicked"]);
    assert!(r.conns_of("bob").is_empty());
    assert_eq!(r.online_users(), 2);
    // Kicked users may come back.
    join(&mut r, 13, user("bob", false));
    // Members cannot kick.
    let fx = kick(&mut r, ALICE, "bob");
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
}

#[test]
fn moderation_target_rules() {
    let mut r = room();
    join(&mut r, 40, user("mod", false));
    join(&mut r, 41, user("mod2", false));
    join(&mut r, 42, user("root", true));
    for m in ["mod", "mod2"] {
        cmd(
            &mut r,
            T0,
            OWNER,
            ClientCmd::MemberRole {
                user_id: m.into(),
                role: AssignableRole::Moderator,
            },
        );
    }
    // Nobody acts on the owner, not even an admin.
    assert_eq!(
        errors(&kick(&mut r, 40, "owner")),
        vec![ErrorCode::Forbidden]
    );
    assert_eq!(
        errors(&kick(&mut r, 42, "owner")),
        vec![ErrorCode::Forbidden]
    );
    // Moderators cannot act on moderators or admins; the owner cannot act on admins.
    assert_eq!(
        errors(&kick(&mut r, 40, "mod2")),
        vec![ErrorCode::Forbidden]
    );
    assert_eq!(
        errors(&kick(&mut r, 40, "root")),
        vec![ErrorCode::Forbidden]
    );
    assert_eq!(
        errors(&kick(&mut r, OWNER, "root")),
        vec![ErrorCode::Forbidden]
    );
    // Not yourself; unknown users.
    assert_eq!(
        errors(&kick(&mut r, 40, "mod")),
        vec![ErrorCode::BadRequest]
    );
    assert_eq!(
        errors(&kick(&mut r, 40, "ghost")),
        vec![ErrorCode::NotFound]
    );
    // Allowed: moderator → member, owner → moderator, admin → moderator.
    assert!(errors(&kick(&mut r, 40, "alice")).is_empty());
    assert!(errors(&kick(&mut r, OWNER, "mod2")).is_empty());
    assert!(errors(&kick(&mut r, 42, "mod")).is_empty());
    // Commands from a kicked connection are ignored.
    assert!(kick(&mut r, 40, "bob").is_empty());
    // Role changes are owner-only.
    join(&mut r, 43, user("mod", false));
    let fx = cmd(
        &mut r,
        T0,
        43,
        ClientCmd::MemberRole {
            user_id: "bob".into(),
            role: AssignableRole::Moderator,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
}

#[test]
fn ban_and_unban() {
    let mut r = room();
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberBan {
            user_id: "bob".into(),
        },
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Kick {
            reason: KickReason::Ban,
            ..
        }
    )));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Persist(PersistOp::Member { user_id, banned: true, .. }) if user_id == "bob"
    )));
    let bans = fx
        .iter()
        .find_map(|e| match e {
            Effect::Send(Target::Conns(c), ServerMsg::Bans { bans }) => {
                Some((c.clone(), bans.clone()))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(bans.0, vec![OWNER], "bans go to privileged users only");
    assert_eq!(bans.1[0].id, "bob");
    assert_eq!(chat_lines(&fx), vec!["BOB was banned"]);

    // A banned user's join is refused with a ban kick.
    match r.join(T0, 30, user("bob", false)) {
        JoinOutcome::Refused(fx) => {
            assert_eq!(
                fx,
                vec![Effect::Kick {
                    conns: vec![30],
                    reason: KickReason::Ban
                }]
            )
        }
        _ => panic!("banned user joined"),
    }
    let ServerMsg::Hello { bans, .. } = r.hello("owner", T0) else {
        panic!()
    };
    assert_eq!(bans.len(), 1);
    let ServerMsg::Hello { bans, .. } = r.hello("alice", T0) else {
        panic!()
    };
    assert!(bans.is_empty());

    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberUnban {
            user_id: "bob".into(),
        },
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Send(_, ServerMsg::Bans { bans }) if bans.is_empty()))
    );
    assert!(matches!(
        r.join(T0, 31, user("bob", false)),
        JoinOutcome::Accepted(_)
    ));
    // Unbanning someone not banned is a no-op.
    assert!(
        cmd(
            &mut r,
            T0,
            OWNER,
            ClientCmd::MemberUnban {
                user_id: "bob".into()
            }
        )
        .is_empty()
    );
}

#[test]
fn perms_merge_and_notify_target() {
    let mut r = room();
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: "alice".into(),
            overrides: PermOverridesPatch {
                control: Some(Some(false)),
                queue: Some(Some(true)),
                chat: None,
                call: None,
            },
        },
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Send(Target::All, ServerMsg::Members { .. })))
    );
    let self_msg = fx.iter().find_map(|e| match e {
        Effect::Send(Target::Conns(c), ServerMsg::SelfChanged { self_ }) => {
            Some((c.clone(), self_.clone()))
        }
        _ => None,
    });
    let (conns, s) = self_msg.unwrap();
    assert_eq!(conns, vec![ALICE]);
    assert!(!s.perms.control && s.perms.queue && s.perms.chat);
    // Partial patch keeps the other overrides.
    cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: "alice".into(),
            overrides: PermOverridesPatch {
                control: Some(None),
                queue: None,
                chat: None,
                call: None,
            },
        },
    );
    let m = r
        .members()
        .into_iter()
        .find(|m| m.user.id == "alice")
        .unwrap();
    assert_eq!(m.overrides.control, None);
    assert_eq!(m.overrides.queue, Some(true));
    // Members cannot change perms.
    let fx = cmd(
        &mut r,
        T0,
        BOB,
        ClientCmd::MemberPerms {
            user_id: "alice".into(),
            overrides: PermOverridesPatch::default(),
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
}

#[test]
fn promotion_shows_bans() {
    let mut r = room();
    cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberBan {
            user_id: "bob".into(),
        },
    );
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberRole {
            user_id: "alice".into(),
            role: AssignableRole::Moderator,
        },
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Send(Target::Conns(c), ServerMsg::Bans { bans }) if c == &vec![ALICE] && bans.len() == 1
    )));
    assert_eq!(r.role_of("alice"), RoomRole::Moderator);
}

#[test]
fn transfer_ownership() {
    let mut r = room();
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::RoomTransfer {
            user_id: "bob".into(),
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::RoomTransfer {
            user_id: "alice".into(),
        },
    );
    assert!(errors(&fx).is_empty());
    assert_eq!(r.owner_id(), "alice");
    assert_eq!(r.role_of("alice"), RoomRole::Owner);
    assert_eq!(r.role_of("owner"), RoomRole::Moderator);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Persist(PersistOp::Room { owner_id, .. }) if owner_id == "alice"
    )));
    assert!(fx.iter().any(|e| matches!(e, Effect::Send(Target::All, ServerMsg::Room { room }) if room.owner_id == "alice")));
    let selfs = fx
        .iter()
        .filter(|e| matches!(e, Effect::Send(_, ServerMsg::SelfChanged { .. })))
        .count();
    assert_eq!(selfs, 2);
    // The previous owner is now a moderator and cannot act on the new owner.
    assert_eq!(
        errors(&kick(&mut r, OWNER, "alice")),
        vec![ErrorCode::Forbidden]
    );
}

#[test]
fn room_update() {
    let mut r = room();
    let upd = |name: Option<&str>| ClientCmd::RoomUpdate {
        name: name.map(String::from),
        settings: Some(RoomSettingsPatch {
            locked: Some(true),
            ..Default::default()
        }),
    };
    assert_eq!(
        errors(&cmd(&mut r, T0, ALICE, upd(Some("x")))),
        vec![ErrorCode::Forbidden]
    );
    assert_eq!(
        errors(&cmd(&mut r, T0, OWNER, upd(Some("   ")))),
        vec![ErrorCode::BadRequest]
    );
    let fx = cmd(&mut r, T0, OWNER, upd(Some("  New name ")));
    assert!(
        matches!(&fx[0], Effect::Persist(PersistOp::Room { name, settings, .. }) if name == "New name" && settings.locked)
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Send(Target::All, ServerMsg::Room { .. })))
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Send(Target::All, ServerMsg::Members { .. })))
    );
    assert_eq!(r.name(), "New name");
    assert!(r.settings().locked);
    // Updates arriving from REST are applied without a persist effect.
    let fx = r.external_update(Some("Via REST".into()), None);
    assert!(!fx.iter().any(|e| matches!(e, Effect::Persist(_))));
    assert_eq!(r.name(), "Via REST");
}

#[test]
fn user_updates_refresh_members() {
    let mut r = room();
    let mut a = user("alice", false);
    assert!(r.user_updated(a.clone()).is_empty(), "unchanged");
    a.name = "Alicia".into();
    a.is_admin = true;
    let fx = r.user_updated(a);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Send(Target::All, ServerMsg::Members { .. })))
    );
    assert!(fx.iter().any(|e| matches!(e, Effect::Send(Target::Conns(c), ServerMsg::SelfChanged { self_ }) if c == &vec![ALICE] && self_.is_admin)));
    assert!(r.user_updated(user("stranger", false)).is_empty());
}

#[test]
fn resume_snapshot_is_paused_at_expected() {
    let mut r = room();
    start(&mut r, T0, media("m1", Some(100.0)));
    let snap = r.resume_snapshot(T0 + START_LEAD_MS + 7_000);
    assert!(!snap.playing);
    assert!((snap.position - 7.0).abs() < 1e-9);
    // During the lead-in the snapshot clamps at 0.
    assert_eq!(r.resume_snapshot(T0).position, 0.0);
}

#[test]
fn room_names() {
    assert_eq!(validate_room_name("  Hi  ").unwrap(), "Hi");
    assert!(validate_room_name("").is_err());
    assert!(validate_room_name(&"x".repeat(61)).is_err());
    assert!(validate_room_name("a\nb").is_err());
    assert!(validate_room_name(&"é".repeat(60)).is_ok());
}

// ------------------------------------------------------------------ call

fn rtc_join(r: &mut RoomState, conn: ConnId, audio: bool, video: bool) -> Vec<Effect> {
    cmd(r, T0, conn, ClientCmd::RtcJoin { audio, video })
}

/// The peer id handed out by an `rtc.join` (asserting it was accepted).
fn joined(fx: &[Effect], conn: ConnId) -> String {
    fx.iter()
        .find_map(|e| match e {
            Effect::CallJoined {
                conn: c, peer_id, ..
            } if *c == conn => Some(peer_id.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no rtc.joined for {conn}: {fx:?}"))
}

fn peer_ids(r: &RoomState) -> Vec<(String, String)> {
    r.call_peers()
        .into_iter()
        .map(|p| (p.user.id, p.peer_id))
        .collect()
}

fn gone(peer: &str) -> Effect {
    Effect::Send(
        Target::All,
        ServerMsg::RtcPeerGone {
            peer_id: peer.into(),
        },
    )
}

fn left(conn: ConnId, reason: RtcLeftReason) -> Effect {
    Effect::Send(Target::Conns(vec![conn]), ServerMsg::RtcLeft { reason })
}

/// Only call-related effects (`rtc.*` messages and `rtc.joined`), in order.
fn call_fx(fx: &[Effect]) -> Vec<Effect> {
    fx.iter()
        .filter(|e| {
            matches!(
                e,
                Effect::CallJoined { .. }
                    | Effect::Send(
                        _,
                        ServerMsg::RtcPeer { .. }
                            | ServerMsg::RtcPeerGone { .. }
                            | ServerMsg::RtcLeft { .. }
                            | ServerMsg::RtcSignal { .. }
                    )
            )
        })
        .cloned()
        .collect()
}

fn signal_data(v: serde_json::Value) -> SignalData {
    serde_json::from_value(v).unwrap()
}

fn set_call(r: &mut RoomState, target: &str, call: Option<bool>) -> Vec<Effect> {
    let fx = cmd(
        r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: target.into(),
            overrides: PermOverridesPatch {
                call: Some(call),
                ..Default::default()
            },
        },
    );
    assert!(errors(&fx).is_empty(), "{fx:?}");
    fx
}

#[test]
fn call_join_state_and_leave() {
    let mut r = room();
    let fx = rtc_join(&mut r, ALICE, true, false);
    let a = joined(&fx, ALICE);
    assert_eq!(
        fx,
        vec![
            Effect::CallJoined {
                conn: ALICE,
                user_id: "alice".into(),
                peer_id: a.clone(),
                peers: Vec::new(),
            },
            Effect::Send(
                Target::All,
                ServerMsg::RtcPeer {
                    peer: RtcPeer {
                        peer_id: a.clone(),
                        user: user("alice", false).to_ref(),
                        audio: true,
                        video: false,
                    }
                }
            ),
        ]
    );
    // The next one gets the others to call.
    let fx = rtc_join(&mut r, BOB, false, false);
    let b = joined(&fx, BOB);
    assert_ne!(a, b);
    let Effect::CallJoined { peers, .. } = &fx[0] else {
        panic!()
    };
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].peer_id, a);
    assert!(peers[0].audio);

    // A newcomer to the room sees the call in hello.
    let fx = join(&mut r, 30, user("carol", false));
    let Effect::Send(_, ServerMsg::Hello { call, .. }) = &fx[0] else {
        panic!()
    };
    assert_eq!(call.max, CALL_MAX);
    let ids: Vec<&str> = call.peers.iter().map(|p| p.peer_id.as_str()).collect();
    assert_eq!(ids, [a.as_str(), b.as_str()]);

    // Camera on: everyone hears about it; repeating the same state is a no-op.
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::RtcState {
            audio: true,
            video: true,
        },
    );
    let [Effect::Send(Target::All, ServerMsg::RtcPeer { peer })] = fx.as_slice() else {
        panic!("{fx:?}")
    };
    assert_eq!(
        (peer.peer_id.as_str(), peer.audio, peer.video),
        (a.as_str(), true, true)
    );
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::RtcState {
            audio: true,
            video: true,
        },
    );
    assert!(fx.is_empty());

    // Leaving on request: no rtc.left, just gone for everyone.
    let fx = cmd(&mut r, T0, ALICE, ClientCmd::RtcLeave);
    assert_eq!(fx, vec![gone(&a)]);
    assert_eq!(peer_ids(&r), [("bob".to_string(), b.clone())]);
    // Leaving again does nothing.
    assert!(cmd(&mut r, T0, ALICE, ClientCmd::RtcLeave).is_empty());
    // Nothing about the call is persisted.
    assert!(!fx.iter().any(|e| matches!(e, Effect::Persist(_))));
}

#[test]
fn another_connection_moves_the_session() {
    let mut r = room();
    let first = joined(&rtc_join(&mut r, ALICE, true, true), ALICE);
    join(&mut r, 20, user("alice", false));

    // A second tab that is not in the call cannot change or end the session.
    assert!(
        cmd(
            &mut r,
            T0,
            20,
            ClientCmd::RtcState {
                audio: false,
                video: false
            }
        )
        .is_empty()
    );
    assert!(cmd(&mut r, T0, 20, ClientCmd::RtcLeave).is_empty());
    assert_eq!(peer_ids(&r).len(), 1);

    let fx = rtc_join(&mut r, 20, false, true);
    let second = joined(&fx, 20);
    assert_ne!(first, second);
    let calls = call_fx(&fx);
    assert_eq!(calls[0], left(ALICE, RtcLeftReason::Moved));
    assert_eq!(calls[1], gone(&first));
    assert!(matches!(calls[2], Effect::CallJoined { conn: 20, .. }));
    assert!(
        matches!(&calls[3], Effect::Send(Target::All, ServerMsg::RtcPeer { peer }) if peer.peer_id == second)
    );
    assert_eq!(calls.len(), 4);
    assert_eq!(peer_ids(&r), [("alice".to_string(), second.clone())]);

    // Now the old tab is the one ignored, and closing it leaves the call alone.
    assert!(
        cmd(
            &mut r,
            T0,
            ALICE,
            ClientCmd::RtcState {
                audio: true,
                video: true
            }
        )
        .is_empty()
    );
    assert!(cmd(&mut r, T0, ALICE, ClientCmd::RtcLeave).is_empty());
    assert!(call_fx(&r.leave(T0, ALICE)).is_empty());
    assert_eq!(peer_ids(&r).len(), 1);

    // Joining again from the same connection restarts the session without `moved`.
    let fx = rtc_join(&mut r, 20, true, true);
    let third = joined(&fx, 20);
    let calls = call_fx(&fx);
    assert_eq!(calls[0], gone(&second));
    assert!(matches!(calls[1], Effect::CallJoined { conn: 20, .. }));
    assert_eq!(calls.len(), 3);

    // Closing the call connection ends it.
    let fx = r.leave(T0, 20);
    assert_eq!(call_fx(&fx), vec![gone(&third)]);
    assert!(r.call_peers().is_empty());
}

#[test]
fn full_call_refuses_newcomers_but_allows_moves() {
    let mut r = room();
    join(&mut r, 30, user("carol", false));
    for c in [OWNER, ALICE, BOB] {
        joined(&rtc_join(&mut r, c, true, false), c);
    }
    let fx = rtc_join(&mut r, 30, true, false);
    assert_eq!(fx, vec![left(30, RtcLeftReason::Full)]);
    assert_eq!(r.call_peers().len(), CALL_MAX);
    // Moving a session never needs a free seat.
    join(&mut r, 21, user("alice", false));
    joined(&rtc_join(&mut r, 21, true, false), 21);
    assert_eq!(r.call_peers().len(), CALL_MAX);
    // A seat frees up when someone leaves.
    cmd(&mut r, T0, BOB, ClientCmd::RtcLeave);
    joined(&rtc_join(&mut r, 30, true, false), 30);
}

#[test]
fn call_needs_the_call_permission() {
    let mut r = new_room(RoomSettings {
        default_call: false,
        ..RoomSettings::default()
    });
    join(&mut r, OWNER, user("owner", false));
    join(&mut r, ALICE, user("alice", false));
    join(&mut r, BOB, user("bob", false));
    assert!(!r.perms_of("alice").call);
    assert!(r.perms_of("owner").call);
    let fx = rtc_join(&mut r, ALICE, true, false);
    assert_eq!(errors(&fx), vec![ErrorCode::Forbidden]);
    assert!(r.call_peers().is_empty());
    joined(&rtc_join(&mut r, OWNER, true, false), OWNER);
    // A per-member override beats the room default.
    set_call(&mut r, "alice", Some(true));
    joined(&rtc_join(&mut r, ALICE, true, false), ALICE);
    // Moderators always may.
    cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberRole {
            user_id: "bob".into(),
            role: AssignableRole::Moderator,
        },
    );
    joined(&rtc_join(&mut r, BOB, true, false), BOB);
}

#[test]
fn revoking_call_per_member_ends_the_session() {
    let mut r = room();
    let a = joined(&rtc_join(&mut r, ALICE, true, true), ALICE);
    let b = joined(&rtc_join(&mut r, BOB, true, true), BOB);
    let fx = set_call(&mut r, "alice", Some(false));
    assert_eq!(
        call_fx(&fx),
        vec![left(ALICE, RtcLeftReason::Forbidden), gone(&a)]
    );
    // Alice is told about her new perms as well.
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Send(Target::Conns(c), ServerMsg::SelfChanged { self_ }) if c == &vec![ALICE] && !self_.perms.call
    )));
    assert_eq!(peer_ids(&r), [("bob".to_string(), b)]);
    // Overrides persist (the call itself never does).
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Persist(PersistOp::Member { user_id, overrides, .. })
            if user_id == "alice" && overrides.call == Some(false)
    )));
    assert_eq!(
        errors(&rtc_join(&mut r, ALICE, true, true)),
        vec![ErrorCode::Forbidden]
    );
    // Unrelated permission changes leave participants alone.
    set_override(&mut r, "bob", Some(false));
    assert_eq!(r.call_peers().len(), 1);
}

#[test]
fn revoking_call_via_room_default_ends_member_sessions() {
    let mut r = room();
    let o = joined(&rtc_join(&mut r, OWNER, true, true), OWNER);
    let a = joined(&rtc_join(&mut r, ALICE, true, true), ALICE);
    let b = joined(&rtc_join(&mut r, BOB, true, true), BOB);
    // Bob keeps his explicit grant.
    set_call(&mut r, "bob", Some(true));
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::RoomUpdate {
            name: None,
            settings: Some(RoomSettingsPatch {
                default_call: Some(false),
                ..Default::default()
            }),
        },
    );
    assert!(errors(&fx).is_empty());
    assert!(
        matches!(fx[0], Effect::Persist(PersistOp::Room { settings, .. }) if !settings.default_call)
    );
    assert_eq!(
        call_fx(&fx),
        vec![left(ALICE, RtcLeftReason::Forbidden), gone(&a)]
    );
    let ids: Vec<String> = peer_ids(&r).into_iter().map(|(_, p)| p).collect();
    assert_eq!(ids, [o, b]);
    // The same through REST.
    let fx = r.external_update(
        None,
        Some(RoomSettingsPatch {
            default_call: Some(true),
            ..Default::default()
        }),
    );
    assert!(call_fx(&fx).is_empty());
    assert!(r.perms_of("alice").call);
}

#[test]
fn kick_ban_and_disconnect_end_sessions() {
    let mut r = room();
    join(&mut r, 30, user("carol", false));
    let a = joined(&rtc_join(&mut r, ALICE, true, true), ALICE);
    let b = joined(&rtc_join(&mut r, BOB, true, true), BOB);
    let c = joined(&rtc_join(&mut r, 30, true, true), 30);

    let fx = kick(&mut r, OWNER, "bob");
    assert!(matches!(fx[0], Effect::Kick { .. }));
    assert_eq!(call_fx(&fx), vec![gone(&b)]);

    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberBan {
            user_id: "alice".into(),
        },
    );
    assert!(matches!(fx[0], Effect::Kick { .. }));
    assert_eq!(call_fx(&fx), vec![gone(&a)]);

    // Account disabled / signed out: the actor disconnects the connections.
    let fx = r.disconnect(T0, &[30]);
    assert_eq!(call_fx(&fx), vec![gone(&c)]);
    assert!(r.call_peers().is_empty());
}

#[test]
fn displaced_call_connection_ends_the_session() {
    let mut r = room();
    let a = joined(&rtc_join(&mut r, ALICE, true, true), ALICE);
    for c in 0..MAX_CONNS_PER_USER as ConnId - 1 {
        join(&mut r, 100 + c, user("alice", false));
    }
    // A ninth connection pushes out ALICE, the call connection.
    let fx = join(&mut r, 200, user("alice", false));
    assert!(matches!(fx[0], Effect::Kick { .. }));
    assert_eq!(call_fx(&fx), vec![gone(&a)]);
    assert!(r.call_peers().is_empty());
}

#[test]
fn signals_are_relayed_between_participants_only() {
    let mut r = room();
    join(&mut r, 20, user("alice", false));
    let a = joined(&rtc_join(&mut r, ALICE, true, true), ALICE);
    let b = joined(&rtc_join(&mut r, BOB, true, true), BOB);
    let data =
        signal_data(serde_json::json!({ "candidate": { "candidate": "a=x", "sdpMid": "0" } }));
    let signal = |to: &str| ClientCmd::RtcSignal {
        to: to.into(),
        data: data.clone(),
    };

    let fx = cmd(&mut r, T0, ALICE, signal(&b));
    assert_eq!(
        fx,
        vec![Effect::Send(
            Target::Conns(vec![BOB]),
            ServerMsg::RtcSignal {
                from: a.clone(),
                data: data.clone(),
            }
        )]
    );
    let fx = cmd(&mut r, T0, BOB, signal(&a));
    assert!(
        matches!(&fx[..], [Effect::Send(Target::Conns(c), ServerMsg::RtcSignal { from, .. })] if c == &vec![ALICE] && *from == b)
    );

    // Not in the call (the owner), not the call connection (alice's other tab), unknown
    // target, or oneself: dropped silently.
    assert!(cmd(&mut r, T0, OWNER, signal(&b)).is_empty());
    assert!(cmd(&mut r, T0, 20, signal(&b)).is_empty());
    assert!(cmd(&mut r, T0, ALICE, signal("nobody")).is_empty());
    assert!(cmd(&mut r, T0, ALICE, signal(&a)).is_empty());
    // A target that left is no longer reachable.
    cmd(&mut r, T0, BOB, ClientCmd::RtcLeave);
    assert!(cmd(&mut r, T0, ALICE, signal(&b)).is_empty());

    // Oversized payloads are refused, even when they would be dropped anyway.
    let big =
        signal_data(serde_json::json!({ "description": { "sdp": "x".repeat(MAX_SIGNAL_BYTES) } }));
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::RtcSignal {
            to: b.clone(),
            data: big,
        },
    );
    assert_eq!(errors(&fx), vec![ErrorCode::BadRequest]);
    // Just under the cap is fine.
    let near = signal_data(serde_json::json!({ "c": "x".repeat(MAX_SIGNAL_BYTES - 8) }));
    assert_eq!(near.len(), MAX_SIGNAL_BYTES);
    let fx = cmd(
        &mut r,
        T0,
        ALICE,
        ClientCmd::RtcSignal { to: b, data: near },
    );
    assert!(errors(&fx).is_empty());
}

// ------------------------------------------------------------------ reactions

#[test]
fn reactions() {
    let mut r = room();
    let react =
        |r: &mut RoomState, conn, e: &str| cmd(r, T0, conn, ClientCmd::React { emoji: e.into() });
    for e in REACTIONS {
        let fx = react(&mut r, ALICE, e);
        assert_eq!(
            fx,
            vec![Effect::Send(
                Target::All,
                ServerMsg::Reaction {
                    user_id: "alice".into(),
                    emoji: e.into(),
                }
            )]
        );
    }
    assert_eq!(REACTIONS.join(" "), "👍 ❤️ 😂 😮 😢 👏 🔥 🎉");
    // The heart with or without its variation selector: broadcast canonically.
    for e in ["\u{2764}", "\u{2764}\u{FE0F}"] {
        let fx = react(&mut r, BOB, e);
        assert!(
            matches!(&fx[..], [Effect::Send(_, ServerMsg::Reaction { emoji, .. })] if emoji == "❤️")
        );
    }
    assert_eq!(canonical_reaction("👍\u{FE0F}"), Some("👍"));
    for bad in ["🙂", "", "\u{FE0F}", "👍👍", "👍🏽", " 👍", "heart"] {
        assert_eq!(
            errors(&react(&mut r, ALICE, bad)),
            vec![ErrorCode::BadRequest],
            "{bad:?}"
        );
    }
    // Not stored, no chat line.
    let Effect::Send(_, ServerMsg::Hello { chat, .. }) = &join(&mut r, 40, user("dave", false))[0]
    else {
        panic!()
    };
    assert!(chat.iter().all(|m| m.kind == ChatKind::System));
    // Needs perms.chat.
    cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: "alice".into(),
            overrides: PermOverridesPatch {
                chat: Some(Some(false)),
                ..Default::default()
            },
        },
    );
    assert_eq!(
        errors(&react(&mut r, ALICE, "👍")),
        vec![ErrorCode::Forbidden]
    );
}

#[test]
fn rejoin_cool_down_is_per_user_across_connections() {
    let mut r = room();
    join(&mut r, 20, user("alice", false));
    let at = |r: &mut RoomState, now: i64, conn: ConnId| {
        cmd(
            r,
            now,
            conn,
            ClientCmd::RtcJoin {
                audio: true,
                video: false,
            },
        )
    };
    // Six joins in quick succession, alternating tabs: all accepted.
    let mut last = String::new();
    for i in 0..CALL_REJOIN_MAX as i64 {
        let conn = if i % 2 == 0 { ALICE } else { 20 };
        last = joined(&at(&mut r, T0 + i * 100, conn), conn);
    }
    // The seventh within the window is refused from either connection, and the
    // session in place is left alone (no rtc.left, no peer.gone, same peer id).
    for conn in [ALICE, 20] {
        let fx = at(&mut r, T0 + 1_000, conn);
        assert_eq!(errors(&fx), vec![ErrorCode::RateLimited]);
        assert!(call_fx(&fx).is_empty(), "{fx:?}");
    }
    assert_eq!(peer_ids(&r), [("alice".to_string(), last.clone())]);
    // Other users are not affected.
    joined(&rtc_join(&mut r, BOB, true, false), BOB);
    // Refusals were not counted: once the first join is 10 s old, one more fits...
    joined(&at(&mut r, T0 + CALL_REJOIN_WINDOW_MS, ALICE), ALICE);
    // ...but not two (the second-oldest is still inside the window).
    let fx = at(&mut r, T0 + CALL_REJOIN_WINDOW_MS, ALICE);
    assert_eq!(errors(&fx), vec![ErrorCode::RateLimited]);
    // Later, the full allowance is back.
    for i in 0..CALL_REJOIN_MAX as i64 {
        joined(&at(&mut r, T0 + 30_000 + i, ALICE), ALICE);
    }
    // A refusal for a full call is not counted as a join either.
    let mut r = room();
    join(&mut r, 30, user("carol", false));
    for c in [OWNER, ALICE, BOB] {
        joined(&rtc_join(&mut r, c, true, false), c);
    }
    for _ in 0..10 {
        assert_eq!(at(&mut r, T0, 30), vec![left(30, RtcLeftReason::Full)]);
    }
    cmd(&mut r, T0, BOB, ClientCmd::RtcLeave);
    joined(&at(&mut r, T0, 30), 30);
}

#[test]
fn meta_title_needs_control_or_queue() {
    let set = |r: &mut RoomState, control: bool, queue: bool| {
        let fx = cmd(
            r,
            T0,
            OWNER,
            ClientCmd::MemberPerms {
                user_id: "bob".into(),
                overrides: PermOverridesPatch {
                    control: Some(Some(control)),
                    queue: Some(Some(queue)),
                    ..Default::default()
                },
            },
        );
        assert!(errors(&fx).is_empty(), "{fx:?}");
    };
    // Bob (the `meta` helper's sender) with neither: title ignored, no error.
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    set(&mut r, false, false);
    let seq = r.playback().seq;
    assert!(meta(&mut r, "m1", None, Some("Spoofed")).is_empty());
    assert_eq!(r.playback().seq, seq);
    // His duration is still taken; the title in the same message is not.
    let fx = meta(&mut r, "m1", Some(120.0), Some("Spoofed"));
    let m = playbacks(&fx)[0].0.media.clone().unwrap();
    assert_eq!(
        (m.duration, m.title.as_str()),
        (Some(120.0), YOUTUBE_PLACEHOLDER_TITLE)
    );
    // The owner's title is accepted.
    let fx = cmd(
        &mut r,
        T0 + 200,
        OWNER,
        ClientCmd::Meta {
            media_id: "m1".into(),
            duration: None,
            title: Some("Real".into()),
        },
    );
    assert_eq!(playbacks(&fx)[0].0.media.clone().unwrap().title, "Real");

    // Either permission alone is enough.
    for (control, queue) in [(true, false), (false, true)] {
        let mut r = room();
        start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
        set(&mut r, control, queue);
        let fx = meta(&mut r, "m1", None, Some("Real"));
        assert_eq!(playbacks(&fx)[0].0.media.clone().unwrap().title, "Real");
    }
}

#[test]
fn meta_title_drops_invisible_format_characters() {
    // Dropped, not turned into spaces; whitespace around them still collapses.
    assert_eq!(
        clean_title("Ne\u{200B}ver\u{00AD} \u{200D} Gonna\u{FEFF}").as_deref(),
        Some("Never Gonna")
    );
    // Bidi overrides, embeddings, isolates and marks.
    assert_eq!(
        clean_title("\u{202E}evil\u{202C}\u{2066}x\u{2069}\u{200E}\u{200F}\u{061C}").as_deref(),
        Some("evilx")
    );
    let every = [
        '\u{00AD}', '\u{061C}', '\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}',
        '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2060}', '\u{2061}',
        '\u{2062}', '\u{2063}', '\u{2064}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        '\u{FEFF}', '\u{FFF9}', '\u{FFFA}', '\u{FFFB}',
    ];
    for c in every {
        assert_eq!(
            clean_title(&format!("a{c}b")).as_deref(),
            Some("ab"),
            "{c:?}"
        );
    }
    // Neighbours of the ranges survive.
    assert_eq!(
        clean_title("a\u{2065}b\u{2010}c").as_deref(),
        Some("a\u{2065}b\u{2010}c")
    );
    // Invisible characters do not count towards the length.
    let t = clean_title(&"\u{200B}a".repeat(300)).unwrap();
    assert_eq!(t, "a".repeat(MEDIA_TITLE_MAX_CHARS));
    // Nothing visible left → no title, and the placeholder stays.
    let only: String = every.iter().chain([' ', '\n'].iter()).collect();
    assert_eq!(clean_title(&only), None);
    let mut r = room();
    start(&mut r, T0, yt("m1", YOUTUBE_PLACEHOLDER_TITLE));
    assert!(meta(&mut r, "m1", None, Some("\u{202E}\u{200B} \u{FEFF}")).is_empty());
    assert_eq!(
        r.playback().media.as_ref().unwrap().title,
        YOUTUBE_PLACEHOLDER_TITLE
    );
}

#[test]
fn file_subtitle_changes_update_current_and_queued_media() {
    let mut r = room();
    let file = |id: &str| Media {
        source: MediaSource::File,
        ref_: Some("f1".into()),
        url: "/api/files/f1/stream".into(),
        ..media(id, Some(60.0))
    };
    start(&mut r, T0, file("cur"));
    r.queue_resolved(T0, OWNER, None, QueueMode::Last, Ok(file("q1")));
    r.queue_resolved(T0, OWNER, None, QueueMode::Last, Ok(media("other", None)));
    let seq = r.playback().seq;
    let track = Subtitle {
        id: "s1".into(),
        file_id: "f1".into(),
        label: "Persian".into(),
        language: Some("fa".into()),
        origin: "upload".into(),
        url: "/api/subtitles/s1.vtt?v=1".into(),
        created_at: T0,
    };

    // Another file: nothing happens.
    assert!(
        r.file_subtitles_changed("f2", std::slice::from_ref(&track))
            .is_empty()
    );

    let fx = r.file_subtitles_changed("f1", std::slice::from_ref(&track));
    let pb = playbacks(&fx);
    assert_eq!(pb.len(), 1);
    assert_eq!(pb[0].2, PlaybackCause::Media);
    assert_eq!(
        pb[0].0.media.as_ref().unwrap().subtitles,
        std::slice::from_ref(&track)
    );
    assert!(r.playback().seq > seq);
    assert!(has_queue_msg(&fx) && has_persist_queue(&fx));
    assert_eq!(r.queue()[0].subtitles, std::slice::from_ref(&track));
    assert!(r.queue()[1].subtitles.is_empty());

    // Same list again: no broadcast.
    assert!(
        r.file_subtitles_changed("f1", std::slice::from_ref(&track))
            .is_empty()
    );
    // Removal.
    let fx = r.file_subtitles_changed("f1", &[]);
    assert_eq!(playbacks(&fx).len(), 1);
    assert!(r.playback().media.as_ref().unwrap().subtitles.is_empty());
    assert!(r.queue()[0].subtitles.is_empty());
}

#[test]
fn guests_start_without_control_and_queue_and_leave_no_trace() {
    let mut r = room();
    let guest = UserBrief {
        guest: true,
        ..user("gus", false)
    };
    const GUS: ConnId = 4;
    join(&mut r, GUS, guest);
    let p = r.perms_of("gus");
    assert_eq!(
        (p.control, p.queue, p.chat, p.call),
        (false, false, true, true)
    );
    assert!(r.perms_of("alice").control && r.perms_of("alice").queue);
    // An override works as for anyone; promotion and ownership do not.
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberPerms {
            user_id: "gus".into(),
            overrides: PermOverridesPatch {
                queue: Some(Some(true)),
                ..Default::default()
            },
        },
    );
    assert!(errors(&fx).is_empty());
    assert!(r.perms_of("gus").queue);
    for c in [
        ClientCmd::MemberRole {
            user_id: "gus".into(),
            role: AssignableRole::Moderator,
        },
        ClientCmd::RoomTransfer {
            user_id: "gus".into(),
        },
    ] {
        assert_eq!(errors(&cmd(&mut r, T0, OWNER, c)), [ErrorCode::Forbidden]);
    }
    // Banned: deleted, not remembered as a ban.
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::MemberBan {
            user_id: "gus".into(),
        },
    );
    assert!(fx.contains(&Effect::Persist(PersistOp::DeleteGuest("gus".into()))));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Kick { conns, reason: KickReason::Ban } if conns == &vec![GUS]
    )));
    assert!(!r.is_online("gus") && !r.is_guest("gus"));
    assert!(r.bans().is_empty());

    // Removed from outside (link switched off).
    join(
        &mut r,
        5,
        UserBrief {
            guest: true,
            ..user("gwen", false)
        },
    );
    let fx = r.remove_users(&["gwen".into()], KickReason::GuestAccessOff);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Kick {
            reason: KickReason::GuestAccessOff,
            ..
        }
    )));
    assert_eq!(r.online_users(), 3);
}

#[test]
fn a_demo_room_is_locked() {
    let mut r = RoomState::new(RoomInit {
        id: "demo1".into(),
        name: "Demo room".into(),
        owner_id: "owner".into(),
        settings: RoomSettings::default(),
        playback: Playback {
            media: Some(media("m1", Some(10.0))),
            ..Playback::idle(T0)
        },
        queue: Vec::new(),
        roster: Vec::new(),
        chat_id_prefix: "c-".into(),
        call_max: CALL_MAX,
        new_peer_id: peer_id,
        policy: RoomPolicy {
            production: true,
            calls: false,
            demo: true,
        },
    });
    join(&mut r, OWNER, user("owner", false));
    join(&mut r, ALICE, user("alice", true));
    assert!(!r.perms_of("owner").queue && !r.perms_of("alice").queue);
    assert!(r.perms_of("owner").control);
    for c in [
        ClientCmd::QueueAdd {
            url: Some("https://x.example/b.mp4".into()),
            file_id: None,
            mode: QueueMode::Now,
        },
        ClientCmd::QueueNext,
        ClientCmd::Stop,
        ClientCmd::RoomUpdate {
            name: Some("Mine".into()),
            settings: None,
        },
        ClientCmd::RoomTransfer {
            user_id: "alice".into(),
        },
    ] {
        assert_eq!(errors(&cmd(&mut r, T0, OWNER, c)), [ErrorCode::Forbidden]);
    }
    // Played to the end, it stays there; seeking back revives it.
    let fx = cmd(
        &mut r,
        T0,
        OWNER,
        ClientCmd::Play {
            position: 9.0,
            seq: 0,
        },
    );
    assert_eq!(playbacks(&fx).len(), 1);
    let fx = r.tick(T0 + 5_000);
    assert_eq!(playbacks(&fx)[0].2, PlaybackCause::Ended);
    assert!(r.playback().media.is_some() && !r.playback().playing);
    let seq = r.playback().seq;
    let fx = cmd(
        &mut r,
        T0 + 6_000,
        OWNER,
        ClientCmd::Seek { position: 1.0, seq },
    );
    assert_eq!(playbacks(&fx)[0].2, PlaybackCause::Seek);
}
