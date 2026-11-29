//! Opening the worker popup from a row, replacing other popups, and the
//! rule that closing it never kills the worker.
use super::image_paste::{core_id, operations};
use super::worker_fixture::{
    PopupSetup, click_agent, command, draw, finish_terminal, focus, multi, opened, press,
    show_float, single, spawn_command_popup,
};
use super::*;
use crate::input::KeybindAction as A;

fn counting() -> (App, mpsc::Receiver<crate::testcore::FakeCore>) {
    let mut app = single();
    let rx = operations(&mut app);
    core_id(&mut app, "core-fake-1");
    focus(&mut app, "t3");
    draw(&mut app);
    (app, rx)
}

fn outside(app: &mut App) {
    let area = app.frame_area();
    press(app, ratatui::layout::Rect::new(area.x, area.y, 1, 1));
}

fn open_counted() -> (App, mpsc::Receiver<crate::testcore::FakeCore>) {
    let (app, rx) = PopupSetup::open(single(), "t5").counted().drawn().finish();
    (app, rx.expect("counted"))
}

#[tokio::test]
async fn a_click_opens_an_active_worker_popup_over_the_current_tab() {
    let (mut app, _rx) = counting();
    click_agent(&mut app, "t5");
    let popup = app.popup.as_ref().expect("the worker popup is open");
    assert_eq!(popup.terminal, "t5");
    assert_eq!(popup.worker.as_ref().unwrap().parent, "t3");
    assert!(!popup.persistent && popup.owner_tab.is_some());
    assert_eq!(
        popup.pane.spec().map(|spec| spec.role),
        Some(pane::Role::Active)
    );
    assert_eq!(app.focused.as_deref(), Some("t3"));
    assert!(app.peek.is_none());
}

#[tokio::test]
async fn opening_a_worker_parks_a_shown_float_and_replaces_a_command_popup() {
    for by_row in [false, true] {
        let (mut app, _rx) = counting();
        let key = show_float(&mut app);
        draw(&mut app);
        let before = app.pending_actions;
        if by_row {
            click_agent(&mut app, "t5");
        } else {
            app.on_action(A::NextAgent, 120);
        }
        assert_eq!(opened(&app), Some("t5"), "by_row={by_row}");
        assert!(app.floats.get(&key).is_some_and(|entry| entry.restore));
        assert_eq!(app.pending_actions, before, "parking is no kill");
    }

    let (mut app, _rx) = counting();
    spawn_command_popup(&mut app);
    draw(&mut app);
    let before = app.pending_actions;
    click_agent(&mut app, "t5");
    assert_eq!(opened(&app), Some("t5"));
    assert_eq!(
        app.pending_actions,
        before + 1,
        "the command terminal is killed"
    );
}

#[tokio::test]
async fn row_and_plain_outside_presses_close_or_swallow_by_popup_kind() {
    // Another agent row closes a worker popup or a peek, then focuses the row.
    for worker in [true, false] {
        let (mut app, _rx) = counting();
        if worker {
            app.open_worker_popup("t5".into());
        } else {
            app.open_peek("t5".into());
        }
        draw(&mut app);
        let before = app.pending_actions;
        click_agent(&mut app, "t9");
        assert!(app.popup.is_none() && app.peek.is_none(), "worker={worker}");
        assert_eq!(app.focused.as_deref(), Some("t9"));
        assert_eq!(app.pending_actions, before, "worker={worker}");
    }

    // Plain pane area: a float swallows; a worker popup closes by detach.
    let (mut app, _rx) = counting();
    show_float(&mut app);
    draw(&mut app);
    outside(&mut app);
    assert!(app.popup.as_ref().is_some_and(|popup| popup.persistent));
    assert_eq!(app.focused.as_deref(), Some("t3"));

    let (mut app, _rx) = open_counted();
    let before = app.pending_actions;
    outside(&mut app);
    assert!(app.popup.is_none());
    assert_eq!(app.focused.as_deref(), Some("t3"));
    assert_eq!(app.pending_actions, before);
}

#[tokio::test]
async fn a_worker_that_is_gone_shows_a_notice_and_opens_nothing() {
    let (mut app, _rx) = counting();
    app.open_worker_popup("t77".into());
    assert!(app.popup.is_none());
    assert_eq!(app.notice.as_ref().unwrap().title, "Worker unavailable");
}

fn close_by_x(app: &mut App) {
    press(app, app.hit_map.extra.popup_buttons.unwrap().close);
}
fn close_by_outside(app: &mut App) {
    outside(app);
}
fn close_by_tab_change(app: &mut App) {
    app.focused = Some("t9".into());
    app.refresh_projection();
    app.reconcile_published_view();
}
fn close_by_finish(app: &mut App) {
    finish_terminal(app, "t5");
}

#[tokio::test]
async fn every_close_detaches_the_worker_and_never_kills_it() {
    for (name, close) in [
        ("x", close_by_x as fn(&mut App)),
        ("outside", close_by_outside),
        ("tab change", close_by_tab_change),
        ("worker finished", close_by_finish),
    ] {
        let (mut app, _rx) = open_counted();
        let before = app.pending_actions;
        close(&mut app);
        assert!(opened(&app) != Some("t5"), "{name}: still open");
        assert_eq!(
            app.pending_actions, before,
            "{name}: an action was submitted"
        );
        assert!(
            app.notice.is_none(),
            "{name}: {:?}",
            app.notice.as_ref().map(|n| &n.body)
        );
    }

    // Opening a command popup over it submits only that command's run.
    let (mut app, _rx) = open_counted();
    let before = app.pending_actions;
    app.run_custom_command(&command(false));
    assert!(app.popup.is_none());
    assert_eq!(app.pending_actions, before + 1);
}

#[tokio::test]
async fn a_remote_worker_opens_from_its_row_too() {
    let mut app = multi();
    focus(&mut app, "t1");
    draw(&mut app);
    let rect = app
        .hit_map
        .endpoint_agents
        .iter()
        .find(|(_, _, id)| id == "host-a/t5")
        .unwrap()
        .0;
    press(&mut app, rect);
    assert_eq!(opened(&app), Some("host-a/t5"));
    assert_eq!(
        app.popup.as_ref().unwrap().worker.as_ref().unwrap().parent,
        "host-a/t3"
    );
}

// ---- click-through is opt-in -----------------------------------------

fn flag_off() -> App {
    let (mut app, _rx) = counting();
    app.shell.nest_worker_terminals = false;
    app.shell.agent_panel_space_headers = true;
    app.refresh_projection();
    draw(&mut app);
    app
}

fn swallows_row_and_header(app: &mut App) {
    draw(app);
    let header = app.hit_map.extra.agent_space_headers[0].0;
    let before = app.pending_actions;
    click_agent(app, "t9");
    press(app, header);
    assert_eq!(app.focused.as_deref(), Some("t3"));
    assert!(app.shell_state.collapsed_agent_spaces.is_empty());
    assert_eq!(app.pending_actions, before);
}

#[tokio::test]
async fn flag_off_popups_swallow_rows_and_headers_as_upstream() {
    let mut app = flag_off();
    let key = show_float(&mut app);
    swallows_row_and_header(&mut app);
    assert!(app.popup.as_ref().is_some_and(|popup| popup.persistent));
    assert!(!app.floats.contains_key(&key));

    let mut app = flag_off();
    spawn_command_popup(&mut app);
    swallows_row_and_header(&mut app);
    assert_eq!(
        app.popup.as_ref().map(|popup| popup.terminal.as_str()),
        Some("t8")
    );

    let mut app = flag_off();
    app.open_peek("t5".into());
    draw(&mut app);
    let before = app.pending_actions;
    click_agent(&mut app, "t9");
    assert!(app.peek.is_none(), "an outside press closes a peek");
    assert_eq!(app.focused.as_deref(), Some("t3"), "the row did not act");
    assert_eq!(app.pending_actions, before);
}
