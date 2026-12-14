use super::*;
use gitcomet_state::history_filter::HistoryFilterMsg;

pub(super) fn model(host: &PopoverHost, repo_id: RepoId) -> ContextMenuModel {
    let repo = host.state.repos.iter().find(|repo| repo.id == repo_id);
    let current_scope = repo
        .map(|repo| repo.history_state.history_scope)
        .unwrap_or_default();
    model_for_scope(repo_id, current_scope)
}

fn model_for_scope(
    repo_id: RepoId,
    current_scope: gitcomet_core::domain::LogScope,
) -> ContextMenuModel {
    let mut items = vec![
        ContextMenuItem::Header("History mode".into()),
        ContextMenuItem::Separator,
    ];
    let current_scope = if current_scope == gitcomet_core::domain::HistoryMode::AllBranches {
        gitcomet_core::domain::HistoryMode::FullReachable
    } else {
        current_scope
    };
    items.extend(
        crate::view::history_mode::history_mode_ui_specs()
            .iter()
            .filter(|spec| spec.mode != gitcomet_core::domain::HistoryMode::AllBranches)
            .map(|spec| ContextMenuItem::Entry {
                label: spec.label.into(),
                icon: (spec.mode == current_scope).then_some("icons/check.svg".into()),
                shortcut: Some(spec.shortcut.into()),
                disabled: false,
                action: Box::new(ContextMenuAction::HistoryFilter(
                    HistoryFilterMsg::SetScope {
                        repo_id,
                        scope: spec.mode,
                    },
                )),
            }),
    );
    ContextMenuModel::new(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_marks_current_history_mode() {
        let model = super::model_for_scope(RepoId(11), gitcomet_core::domain::LogScope::MergesOnly);

        assert!(model.items.iter().any(|item| {
            matches!(
                item,
                ContextMenuItem::Entry { label, icon, .. }
                    if label.as_ref() == "Merges only"
                        && icon
                            .as_ref()
                            .is_some_and(|icon| icon.as_ref() == "icons/check.svg")
            )
        }));
    }

    #[test]
    fn history_mode_menu_has_only_traversal_choices() {
        let model =
            super::model_for_scope(RepoId(11), gitcomet_core::domain::LogScope::FullReachable);

        let actions: Vec<_> = model
            .items
            .iter()
            .filter_map(|item| match item {
                ContextMenuItem::Entry { action, .. } => Some(action),
                _ => None,
            })
            .collect();
        assert_eq!(actions.len(), 4);
        assert!(actions.iter().all(|action| matches!(action.as_ref(),
            ContextMenuAction::HistoryFilter(HistoryFilterMsg::SetScope { scope, .. })
                if *scope != gitcomet_core::domain::HistoryMode::AllBranches)));
    }

    #[test]
    fn model_has_no_focus_section_while_nothing_is_focused() {
        let model =
            super::model_for_scope(RepoId(11), gitcomet_core::domain::LogScope::FullReachable);

        assert!(!model.items.iter().any(|item| matches!(
            item,
            ContextMenuItem::Entry { label, .. } if label.as_ref() == "Stop focus"
        )));
    }
}
