//! A hidden worker's status as the Herdr app reads a child with no pane: a
//! finished child is idle, `error` is blocked, and the parent takes the
//! urgency of its most urgent child.
use super::agent_fixtures::spaced;
use super::worker_popup::row_app;
use super::*;
use crate::chrome::status::AgentStatus;
use crate::config::AgentPanelSortConfig;
use crate::sidebar::fixture::{agent, status};
use crate::test_workers::unseen;
use crate::waiting::{Fingerprint, Verdict};
use hc_proto::terminal::{Foreground, Terminal};

fn parent(word: &str) -> Terminal {
    let mut parent = spaced("t3", "S", 0);
    parent.status = Some(status(word));
    parent
}

fn worker(address: &str, parent: &str, word: &str, created_ms: u64) -> Terminal {
    let mut worker = agent(address, word);
    worker.created_ms = created_ms;
    worker.parent = Some(parent.into());
    worker.name = Some(format!("name-{address}"));
    worker.foreground = Some(Foreground {
        pid: 4242,
        name: "codex".into(),
        argv: vec!["codex".into()],
        cwd: "/home/user/proj".into(),
    });
    worker
}

fn app_of(terms: Vec<Terminal>) -> App {
    let mut app = row_app(terms, vec![]);
    app.focused = Some("t3".into());
    app.refresh_projection();
    app
}

fn status_of(app: &App, id: &str) -> AgentStatus {
    app.projection
        .snapshot
        .agents
        .iter()
        .find(|agent| agent.pane_id == id)
        .unwrap_or_else(|| panic!("no row for {id}"))
        .agent_status
}

fn dots(app: &App) -> (AgentStatus, AgentStatus) {
    let snapshot = &app.projection.snapshot;
    (
        snapshot.tabs[0].agent_status,
        snapshot.workspaces[0].agent_status,
    )
}

fn verdict(app: &mut App, id: &str, waiting: bool) {
    let terminal = app.view.inventory.get(id).unwrap();
    app.waiting.insert(
        id.to_owned(),
        Verdict {
            fingerprint: Fingerprint::of(terminal).expect("a live reporter with a foreground"),
            waiting,
            candidate: false,
            probed_at: std::time::Instant::now(),
        },
    );
    app.apply_waiting_overlay();
}

#[tokio::test]
async fn a_finished_worker_reads_idle_through_acknowledgement_and_waiting_passes() {
    for parent_word in ["idle", "working", "blocked"] {
        let alone = app_of(vec![parent(parent_word)]);
        let mut app = app_of(vec![
            parent(parent_word),
            unseen(worker("t5", "t3", "done", 1), 5),
        ]);
        for step in 0..3 {
            if step == 1 {
                app.presentation
                    .acknowledge(&mut app.projection, "t5", Some(true), &app.waiting);
            } else if step == 2 {
                verdict(&mut app, "t5", false);
            }
            assert_eq!(
                status_of(&app, "t5"),
                AgentStatus::Idle,
                "{parent_word} step {step}"
            );
            assert_eq!(dots(&app), dots(&alone), "{parent_word} step {step}");
        }
    }
}

#[tokio::test]
async fn waiting_and_error_never_surface_done_and_error_reaches_the_parents_dots() {
    let mut app = app_of(vec![
        parent("idle"),
        unseen(worker("t5", "t3", "done", 1), 5),
    ]);
    verdict(&mut app, "t5", true);
    assert_eq!(status_of(&app, "t5"), AgentStatus::Waiting);
    verdict(&mut app, "t5", false);
    assert_eq!(status_of(&app, "t5"), AgentStatus::Idle);

    for mut worker in [
        worker("t5", "t3", "error", 1),
        worker("t5", "t3", "working", 1),
    ] {
        if worker
            .status
            .as_ref()
            .is_some_and(|status| status.state == "working")
        {
            worker.records.insert("review".into(), status("error"));
        }
        let app = app_of(vec![parent("idle"), worker]);
        assert_eq!(status_of(&app, "t5"), AgentStatus::Blocked);
        assert_eq!(dots(&app), (AgentStatus::Blocked, AgentStatus::Blocked));
    }
}

#[tokio::test]
async fn ordinary_terminals_keep_the_old_words_and_a_kept_worker_reads_done_again() {
    let mut finished = unseen(agent("t9", "done"), 5);
    finished.labels.insert("herdr.space".into(), "U".into());
    let mut broken = agent("t8", "error");
    broken.labels.insert("herdr.space".into(), "U".into());
    broken.created_ms = 1;
    let app = app_of(vec![parent("idle"), finished, broken]);
    assert_eq!(status_of(&app, "t9"), AgentStatus::Done);
    assert_eq!(status_of(&app, "t8"), AgentStatus::Unknown);

    let mut app = app_of(vec![
        parent("idle"),
        unseen(worker("t5", "t3", "done", 1), 5),
    ]);
    assert_eq!(status_of(&app, "t5"), AgentStatus::Idle);
    super::worker_fixture::edit_inventory(&mut app, |terms| {
        for terminal in terms.iter_mut().filter(|terminal| terminal.address == "t5") {
            terminal.labels.insert("herdr.space".into(), "S".into());
            terminal.labels.insert("herdr.tab".into(), "kept".into());
        }
    });
    app.refresh_projection();
    assert_eq!(status_of(&app, "t5"), AgentStatus::Done);
}

#[tokio::test]
async fn a_parent_with_a_blocked_grandchild_sorts_with_the_blocked_rows_and_navigation_agrees() {
    let mut other = spaced("t9", "U", 5);
    other.status = Some(status("working"));
    let mut app = app_of(vec![
        parent("idle"),
        worker("t5", "t3", "idle", 1),
        worker("t6", "t5", "blocked", 2),
        other,
    ]);
    app.shell.agent_panel_sort = AgentPanelSortConfig::Priority;
    app.refresh_projection();
    let order = ["t3", "t5", "t6", "t9"];
    assert_eq!(
        crate::chrome::agents::ordered_agent_pane_ids(
            &app.projection.snapshot,
            AgentPanelSortConfig::Priority
        ),
        order
    );
    let targets = crate::chrome::endpoints::online_agent_targets(
        &app.projection.endpoints,
        &app.projection.active_endpoint_id,
        AgentPanelSortConfig::Priority,
    );
    assert_eq!(
        targets
            .iter()
            .map(|target| target.pane_id.as_str())
            .collect::<Vec<_>>(),
        order
    );
}
