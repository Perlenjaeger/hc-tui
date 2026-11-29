//! Keys while a worker popup is open: they type into the worker, the prefix
//! is a two-key chord that never reaches hc-tui's prefix bindings, and the
//! lock and host text commits follow the popup.
use super::endpoint_nav::pending_attach;
use super::image_paste::{core_id, operations, press_key};
use super::pane_cache::{drive_until, next_attach, serve, with_openers};
use super::worker_fixture::{edit_inventory, show_float};
use super::worker_popup::{multi, opened, press, single};
use super::*;
use hc_vt::{Action as KeyAction, Key, Mods};

pub(super) fn key(app: &mut App, key: Key, mods: Mods, action: KeyAction) {
    press_key(app, term_key(key, mods, action));
}

pub(super) fn ctrl_b(app: &mut App, action: KeyAction) {
    key(app, Key::Char('b'), Mods::CTRL, action);
}

pub(super) fn typed(app: &App) -> usize {
    app.popup
        .as_ref()
        .map_or(0, |popup| popup.pane.input_backlog().0)
}

/// `Alt+Down`/`Alt+Up` as the agent navigation chords.
pub(super) fn nav_live() -> crate::config::LiveKeybindConfig {
    let config: crate::config::Config = toml::from_str(
        "[keys]\nnext_agent = \"alt+down\"\nprevious_agent = \"alt+up\"\n\
         next_tab = \"alt+right\"\nprevious_tab = \"alt+left\"\n\n\
         [[keys.command]]\nkey = \"alt+f\"\ntype = \"popup\"\n\
         command = \"exec \\\"${SHELL:-sh}\\\"\"\n",
    )
    .unwrap();
    config.live_keybinds()
}

/// `single()` with the worker `t5` open, a counted action store and a live
/// `t3` whose pane would show any stray input.
pub(super) fn open_app() -> (App, mpsc::Receiver<crate::testcore::FakeCore>) {
    let mut app = single();
    let rx = operations(&mut app);
    core_id(&mut app, "core-fake-1");
    app.live = nav_live();
    app.focused = Some("t3".into());
    app.refresh_projection();
    app.open_worker_popup("t5".into());
    (app, rx)
}

type K = (Key, Mods, KeyAction);
const P: KeyAction = KeyAction::Press;
const R: KeyAction = KeyAction::Release;
const REPEAT: KeyAction = KeyAction::Repeat;
const CTRL_B: K = (Key::Char('b'), Mods::CTRL, P);
const CTRL_B_UP: K = (Key::Char('b'), Mods::CTRL, R);

fn press_each(app: &mut App, keys: &[K]) {
    for &(key, mods, action) in keys {
        self::key(app, key, mods, action);
    }
}

#[tokio::test]
async fn typing_and_chord_cases_follow_the_popup_rules() {
    for (name, locked, keys, want_typed, want_open, want_actions) in [
        (
            "plain",
            false,
            &[
                (Key::Char('a'), Mods::NONE, P),
                (Key::Enter, Mods::NONE, P),
                (Key::Escape, Mods::NONE, P),
            ][..],
            3,
            true,
            0,
        ),
        (
            "popup chord",
            false,
            &[(Key::Char('f'), Mods::ALT, P)][..],
            1,
            true,
            0,
        ),
        (
            "lock chord",
            false,
            &[(Key::Char('g'), Mods::CTRL, P)][..],
            1,
            true,
            0,
        ),
        (
            "locked plain",
            true,
            &[(Key::Char('a'), Mods::NONE, P)][..],
            1,
            true,
            0,
        ),
        (
            "locked navigation",
            true,
            &[(Key::ArrowDown, Mods::ALT, P)][..],
            1,
            true,
            0,
        ),
        (
            "prefix escape",
            false,
            &[CTRL_B, (Key::Escape, Mods::NONE, P)][..],
            0,
            false,
            0,
        ),
        (
            "prefix enter",
            false,
            &[CTRL_B, (Key::Enter, Mods::NONE, P)][..],
            0,
            false,
            1,
        ),
        ("prefix prefix", false, &[CTRL_B, CTRL_B][..], 1, true, 0),
        (
            "prefix x",
            false,
            &[CTRL_B, (Key::Char('x'), Mods::NONE, P)][..],
            0,
            true,
            0,
        ),
        (
            "locked chord",
            true,
            &[CTRL_B, (Key::ArrowDown, Mods::ALT, P)][..],
            2,
            true,
            0,
        ),
        (
            "locked escape",
            true,
            &[CTRL_B, (Key::Escape, Mods::NONE, P)][..],
            0,
            false,
            0,
        ),
        (
            "locked literal and enter",
            true,
            &[CTRL_B, CTRL_B, CTRL_B, (Key::Enter, Mods::NONE, P)][..],
            3,
            true,
            0,
        ),
    ] {
        let (mut app, _rx) = open_app();
        app.keyboard_locked = locked;
        press_each(&mut app, keys);
        assert_eq!(typed(&app), want_typed, "{name}");
        assert_eq!(app.popup.is_some(), want_open, "{name}");
        assert_eq!(app.pending_actions, want_actions, "{name}");
        assert_eq!(app.keyboard_locked, locked, "{name}");
        assert!(!app.prefix.armed(), "{name}");
        if want_open {
            assert_eq!(opened(&app), Some("t5"), "{name}");
        }
    }
    let (mut app, _rx) = open_app();
    key(&mut app, Key::Char('x'), Mods::NONE, P);
    assert_eq!(app.pane.input_backlog().0, 0, "nothing reaches the parent");
}

#[tokio::test]
async fn a_prefix_armed_in_the_pane_is_not_the_workers_chord() {
    let mut app = single();
    app.live = nav_live();
    app.focused = Some("t3".into());
    app.refresh_projection();
    draw_to(&mut app, 120, 40);
    ctrl_b(&mut app, P);
    assert!(app.prefix.armed());
    let rect = app
        .hit_map
        .agents
        .iter()
        .find(|(_, id)| id == "t5")
        .unwrap()
        .0;
    press(&mut app, rect);
    assert_eq!(opened(&app), Some("t5"));
    assert!(!app.prefix.armed());
    key(&mut app, Key::Char('x'), Mods::NONE, P);
    assert_eq!(typed(&app), 1);
    assert_eq!(opened(&app), Some("t5"));
}

#[tokio::test]
async fn repeats_releases_and_text_commits_follow_the_key_that_own_them() {
    // A held prefix's repeats are neither presses nor program input.
    let (mut app, _rx) = open_app();
    ctrl_b(&mut app, P);
    ctrl_b(&mut app, REPEAT);
    ctrl_b(&mut app, REPEAT);
    assert_eq!(typed(&app), 0);
    assert!(app.prefix.armed());

    // A quick double tap sends one literal press, then its release.
    let (mut app, _rx) = open_app();
    app.host_reports_key_releases = true;
    press_each(&mut app, &[CTRL_B, CTRL_B, CTRL_B_UP]);
    assert_eq!(typed(&app), 2);

    // Held-back presses swallow their releases; typed keys keep theirs.
    let (mut app, _rx) = open_app();
    app.host_reports_key_releases = true;
    press_each(
        &mut app,
        &[
            CTRL_B,
            CTRL_B_UP,
            (Key::Char('x'), Mods::NONE, P),
            (Key::Char('x'), Mods::NONE, R),
        ],
    );
    assert_eq!(typed(&app), 0);
    press_each(
        &mut app,
        &[
            (Key::Char('a'), Mods::NONE, P),
            (Key::Char('a'), Mods::NONE, R),
        ],
    );
    assert_eq!(typed(&app), 2);

    // Under the lock a held prefix and its release replay ahead of the key.
    let (mut app, _rx) = open_app();
    app.keyboard_locked = true;
    app.host_reports_key_releases = true;
    press_each(
        &mut app,
        &[CTRL_B, CTRL_B_UP, (Key::Char('x'), Mods::NONE, P)],
    );
    assert_eq!(typed(&app), 3);
    press_each(
        &mut app,
        &[CTRL_B, (Key::Char('y'), Mods::NONE, P), CTRL_B_UP],
    );
    assert_eq!(typed(&app), 6);

    // Report-all text commits go to the worker, not the pane underneath.
    let (mut app, _rx) = open_app();
    app.host_reports_all_keys = true;
    app.host_reports_key_releases = true;
    for ch in ['h', 'i'] {
        let mut key = term_key(Key::Char(ch), Mods::NONE, P);
        key.text_commit = Some(ch.to_string());
        key.vt_bytes = ch.to_string().into_bytes();
        press_key(&mut app, key);
    }
    assert_eq!(typed(&app), 2);
    assert_eq!(app.pane.input_backlog().0, 0);
}

#[tokio::test]
async fn a_refused_keep_still_swallows_the_enter_release() {
    let mut app = multi();
    operations(&mut app);
    core_id(&mut app, "core-fake-1");
    pending_attach(&mut app);
    app.host_reports_key_releases = true;
    app.focused = Some("t1".into());
    app.refresh_projection();
    app.open_worker_popup("host-a/t5".into());
    ctrl_b(&mut app, P);
    ctrl_b(&mut app, R);
    key(&mut app, Key::Enter, Mods::NONE, P);
    assert_eq!(opened(&app), Some("host-a/t5"));
    key(&mut app, Key::Enter, Mods::NONE, R);
    assert_eq!(typed(&app), 0);
}

#[tokio::test]
async fn the_popup_closing_with_the_prefix_armed_leaves_nothing_armed() {
    let (mut app, _rx) = open_app();
    ctrl_b(&mut app, P);
    assert!(app.prefix.armed());
    edit_inventory(&mut app, |terms| {
        for terminal in terms.iter_mut().filter(|terminal| terminal.address == "t5") {
            terminal.state = "finished".into();
        }
    });
    assert!(app.popup.is_none());
    assert!(!app.prefix.armed());
    key(&mut app, Key::Char('x'), Mods::NONE, P);
    assert_eq!(app.pending_actions, 0);
}

#[tokio::test]
async fn a_locked_prefix_then_x_reaches_the_worker_in_order() {
    let mut app = single();
    app.focused = Some("t3".into());
    app.refresh_projection();
    let mut requests = with_openers(&mut app);
    app.open_worker_popup("t5".into());
    let (core, params) = next_attach(&mut app, &mut requests).await;
    let mut core = serve(core, &params, 1).await;
    core.send_stream(1, hc_proto::frame::Kind::Data, b"\x1b[?9001l$ ")
        .await;
    drive_until(&mut app, |app| {
        app.popup.as_ref().is_some_and(|p| p.pane.has_fresh_paint())
    })
    .await;
    app.keyboard_locked = true;
    ctrl_b(&mut app, P);
    key(&mut app, Key::Char('x'), Mods::NONE, P);
    let mut sent = Vec::new();
    while sent.len() < 2 {
        let read = tokio::select! {
            frame = core.read_stream(1) => frame,
            event = app.pane_rx.recv() => {
                app.pane_event(event.expect("pane event"), Instant::now());
                continue;
            }
        };
        if read.kind == hc_proto::frame::Kind::Data {
            sent.extend_from_slice(&read.payload);
        }
    }
    assert_eq!(sent, b"\x02x");
}

#[tokio::test]
async fn a_shown_float_under_the_lock_is_unchanged_by_the_worker_chord() {
    let mut app = single();
    app.focused = Some("t3".into());
    app.refresh_projection();
    show_float(&mut app);
    app.keyboard_locked = true;
    ctrl_b(&mut app, P);
    assert!(!app.prefix.armed());
    assert_eq!(typed(&app), 1);
    key(&mut app, Key::Escape, Mods::NONE, P);
    assert!(app.popup.is_some());
    assert_eq!(typed(&app), 2);
}
