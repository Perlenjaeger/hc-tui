//! A hidden worker's own name in its agent row: the slot it takes, in every
//! panel mode, and the titles an unnamed worker keeps.

use super::{PanelRow, panel_rows};
use crate::chrome::agent_tree_fixture::{
    NEST, agent_rows, config, config_with_row, lines, plan_terminals, row, worker,
};
use crate::chrome::snapshot::ClientShellSnapshot;
use crate::config::AgentPanelSortConfig::{Priority, Spaces};
use crate::config::{AgentSidebarToken, SidebarTokenStyle};
use crate::project::project_with_options;
use crate::sidebar::fixture::view;
use hc_proto::terminal::Terminal;

fn snapshot(terms: Vec<Terminal>, opts: crate::structure::ReadOptions) -> ClientShellSnapshot {
    project_with_options(&view(terms, vec![]), Some("t1"), opts).snapshot
}

fn first_line(
    snapshot: &ClientShellSnapshot,
    tokens: Vec<AgentSidebarToken>,
    pane: &str,
    width: u16,
) -> String {
    let shell = config_with_row(Spaces, true, tokens);
    let rows = agent_rows(snapshot, &shell);
    lines(row(&rows, pane), &shell, width).remove(0)
}

#[test]
fn a_workers_row_reads_its_own_name_in_every_panel_mode() {
    let snapshot = snapshot(plan_terminals(), NEST);
    for (sort, headers, nested) in [
        (Spaces, true, true),
        (Spaces, false, true),
        (Priority, true, false),
    ] {
        let shell = config(sort, headers);
        let rows = agent_rows(&snapshot, &shell);
        for (pane, name) in [("t2", "task-1"), ("t3", "task-1a"), ("t4", "task-2")] {
            let row = row(&rows, pane);
            let first = lines(row, &shell, 40).remove(0);
            assert!(first.ends_with(name), "{sort:?} {headers}: {first:?}");
            assert!(
                !first.contains("acme-shop"),
                "{sort:?} {headers}: {first:?}"
            );
            assert_eq!(row.depth() > 0, nested, "{sort:?} {headers} {pane}");
        }
        assert!(lines(row(&rows, "t1"), &shell, 40)[0].ends_with("acme-shop"));
    }

    // A reporter stays on the second line; `helper` has none, so its name is
    // not repeated and the row is one line.
    let shell = config(Spaces, true);
    let rows = agent_rows(&snapshot, &shell);
    let task = lines(row(&rows, "t2"), &shell, 40);
    assert_eq!(task[1].trim_start_matches([' ', '│']), "codex");
    let helper = lines(row(&rows, "t5"), &shell, 40);
    assert_eq!(helper.len(), 1, "{helper:?}");
    assert!(helper[0].ends_with("helper"), "{helper:?}");
}

#[test]
fn the_name_takes_the_one_slot_the_configured_rows_have() {
    use AgentSidebarToken::*;
    let hidden = |token: AgentSidebarToken| AgentSidebarToken::Styled {
        token: Box::new(token),
        style: SidebarTokenStyle::default(),
        rules: vec![
            serde_json::from_value(serde_json::json!({"equals": "task-1", "hide": true}))
                .expect("rule"),
        ],
    };
    let snapshot = snapshot(plan_terminals(), NEST);
    let first = |tokens| first_line(&snapshot, tokens, "t2", 40);
    for slot in [Pane, TerminalTitle, TerminalTitleStripped, Agent] {
        let line = first(vec![StateIcon, slot.clone()]);
        assert!(line.ends_with("task-1"), "{slot:?}: {line:?}");
    }
    let styled = first(vec![
        StateIcon,
        AgentSidebarToken::Styled {
            token: Box::new(Workspace),
            style: SidebarTokenStyle {
                bold: Some(true),
                ..SidebarTokenStyle::default()
            },
            rules: Vec::new(),
        },
    ]);
    assert!(styled.ends_with("task-1"), "{styled:?}");
    let both = first(vec![StateIcon, Workspace, Pane, Agent]);
    assert_eq!(both.matches("task-1").count(), 1, "{both:?}");
    for tokens in [
        vec![StateIcon, Tab, StateText],
        vec![StateIcon, hidden(Workspace)],
    ] {
        let line = first(tokens.clone());
        assert!(!line.contains("task-1"), "{tokens:?}: {line:?}");
    }
}

/// `t6`, a worker of `t1` with no name, a reported title and a terminal
/// title; the parent has a tab of its own named `main`.
fn unnamed_worker_terminals() -> Vec<Terminal> {
    let mut terms = plan_terminals();
    terms[0].labels.insert("herdr.tab".into(), "main".into());
    let mut unnamed = worker(("t6", "x"), "t1", Some("working"), "codex", 5);
    unnamed.name = None;
    unnamed.status.as_mut().expect("reporter").title = "fix the build".into();
    unnamed.title = "zsh".into();
    terms.push(unnamed);
    terms
}

#[test]
fn an_unnamed_worker_shows_its_address_in_the_workspace_slot_and_its_titles_elsewhere() {
    use AgentSidebarToken::*;
    let snapshot = snapshot(unnamed_worker_terminals(), NEST);
    let first = |pane, tokens| first_line(&snapshot, tokens, pane, 60);
    let default_rows = first("t6", vec![StateIcon, Workspace, Tab, Pane]);
    assert!(
        default_rows.ends_with("t6 · fix the build"),
        "{default_rows:?}"
    );
    assert!(!first("t2", vec![StateIcon, Workspace, Tab]).contains("main"));
    assert!(first("t1", vec![StateIcon, Workspace, Tab]).ends_with("acme-shop · main"));
    assert!(first("t6", vec![StateIcon, Pane]).ends_with("fix the build"));
    assert!(first("t6", vec![StateIcon, TerminalTitle]).ends_with("zsh"));
    assert!(first("t2", vec![StateIcon, Pane]).ends_with("task-1"));
}

#[test]
fn with_the_setting_off_the_rows_match_the_same_fixture_without_parents() {
    let shell = config(Spaces, true);
    let rows_of = |terms: Vec<Terminal>| {
        let snapshot = snapshot(terms, crate::structure::ReadOptions::default());
        panel_rows(&snapshot, &shell, &Default::default())
            .into_iter()
            .filter_map(|row| match row {
                PanelRow::Agent(row) => {
                    Some((row.pane_id.clone(), lines(&row, &shell, 40), row.depth()))
                }
                PanelRow::Space { .. } => None,
            })
            .collect::<Vec<_>>()
    };
    let unparented = plan_terminals()
        .into_iter()
        .map(|mut terminal| {
            terminal.parent = None;
            terminal
        })
        .collect();
    let linked = rows_of(plan_terminals());
    assert_eq!(linked, rows_of(unparented));
    assert!(linked.iter().all(|(_, _, depth)| *depth == 0));
}
