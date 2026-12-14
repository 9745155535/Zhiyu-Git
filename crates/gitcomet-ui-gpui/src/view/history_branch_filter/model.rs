use crate::i18n::tr;
use gitcomet_core::domain::{HistoryFocus, HistoryFocusSet, HistoryMode};
use gitcomet_state::model::RepoState;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Range {
    Current,
    Selected,
    All,
}

pub(super) enum BranchRow {
    Header(String),
    Branch {
        name: String,
        focus: HistoryFocus,
        current: bool,
    },
}

pub(super) fn range(repo: &RepoState) -> Range {
    let history = &repo.history_state;
    if history.history_focus.is_all_branches()
        || history.history_focus.is_empty() && history.history_scope == HistoryMode::AllBranches
    {
        Range::All
    } else if history.history_focus.is_empty() {
        Range::Current
    } else {
        Range::Selected
    }
}

pub(super) fn label(repo: &RepoState) -> String {
    match range(repo) {
        Range::Current => tr("Current branch").to_owned(),
        Range::All => tr("All branches").to_owned(),
        Range::Selected => match repo.history_state.history_focus.single() {
            Some(focus) => focus.label(),
            None => crate::i18n::format!(
                "{} selected",
                "已选 {} 项",
                repo.history_state.history_focus.len()
            ),
        },
    }
}

pub(super) fn rows(repo: &RepoState, query: &str, selected: &HistoryFocusSet) -> Vec<BranchRow> {
    let mut choices = Vec::new();
    for branch in repo
        .branches
        .ready()
        .into_iter()
        .flat_map(|branches| branches.iter())
    {
        choices.push((
            tr("Local Branches").to_owned(),
            branch.name.clone(),
            HistoryFocus::local_branch(&branch.name),
            repo.head_branch.ready() == Some(&branch.name),
        ));
    }
    for branch in repo
        .remote_branches
        .ready()
        .into_iter()
        .flat_map(|branches| branches.iter())
    {
        choices.push((
            format!("{} · {}", tr("Remote branches"), branch.remote),
            format!("{}/{}", branch.remote, branch.name),
            HistoryFocus::remote_branch(&branch.remote, &branch.name),
            false,
        ));
    }
    // Keep explicit tags, aggregate remotes and vanished selections visible.
    for focus in selected.iter() {
        if !choices.iter().any(|(_, _, known, _)| known == focus) {
            choices.push((
                tr("Other selected refs").to_owned(),
                focus.label(),
                focus.clone(),
                false,
            ));
        }
    }
    choices.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| a.1.cmp(&b.1))
    });
    let mut rows = Vec::new();
    let mut group = None;
    for (section, name, focus, current) in choices {
        if !query.is_empty() && !name.to_lowercase().contains(query) {
            continue;
        }
        if group.as_ref() != Some(&section) {
            rows.push(BranchRow::Header(section.clone()));
            group = Some(section);
        }
        rows.push(BranchRow::Branch {
            name,
            focus,
            current,
        });
    }
    rows
}
