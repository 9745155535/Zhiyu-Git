//! Hosted owners receive the same line/hunk patches with their exact session.
use super::{DiffRenderer, services::DiffCommand};
use crate::view::components;
use gitcomet_state::{
    msg::Msg,
    store::{WorkspaceDiffChange, WorkspaceDiffPatch},
};

impl DiffRenderer {
    pub(in crate::view) fn dispatch_owner_index_change(
        &self,
        msg: &Msg,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let Some(handler) = self
            .hosted_decor
            .as_ref()
            .and_then(|decor| decor.options.on_index_change.clone())
        else {
            return false;
        };
        let Some(binding) = self.store.binding else {
            return true;
        };
        let Some(repo) = self
            .active_repo()
            .filter(|repo| repo.id == binding.repo_id && repo.lifetime() == binding.lifetime)
        else {
            return true;
        };
        let Some(session) = repo.diff_sessions.get(&binding.view) else {
            return true;
        };
        let patch = match msg {
            Msg::StageHunk { repo_id, patch } | Msg::UnstageHunk { repo_id, patch }
                if *repo_id == binding.repo_id && self.store.policy.allow_stage =>
            {
                WorkspaceDiffPatch::Unified {
                    bytes: patch.as_bytes().into(),
                    reverse: matches!(msg, Msg::UnstageHunk { .. }),
                }
            }
            Msg::ApplyPreparedDiffPatch {
                repo_id,
                lifetime,
                view,
                file_rev,
                generation,
                prepared,
            } if *repo_id == binding.repo_id
                && *lifetime == binding.lifetime
                && *view == Some(binding.view)
                && *file_rev == session.diff_file_rev
                && *generation == session.generation
                && prepared.operation() != gitcomet_core::patch_action::PatchOperation::Discard
                && self.store.policy.allow_stage =>
            {
                WorkspaceDiffPatch::Prepared(prepared.clone())
            }
            _ => {
                self.commands.defer(
                    DiffCommand::Toast(
                        components::ToastKind::Warning,
                        crate::i18n::tr(
                            "This comparison only supports staging or unstaging reviewed lines.",
                        )
                        .into(),
                    ),
                    cx,
                );
                return true;
            }
        };
        let change = WorkspaceDiffChange {
            repo_id: binding.repo_id,
            lifetime: binding.lifetime,
            view: binding.view,
            file_rev: session.diff_file_rev,
            generation: session.generation,
            target: session.target.clone(),
            patch,
        };
        cx.defer(move |cx| handler(change, cx));
        true
    }
}
