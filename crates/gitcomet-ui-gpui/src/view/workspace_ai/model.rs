use gitcomet_state::session::{Workspace, WorkspaceId};
use serde_json::{Value, json};

/// Only identity, visible labels and directory mappings affect this preview.
/// Drafts, live branches, history filters and other UI preferences do not.
pub(super) fn catalog_key(spaces: &[Workspace]) -> Value {
    Value::Array(spaces.iter().map(|space| json!({
        "id": space.id,
        "name": space.display_name(),
        "contexts": space.contexts,
        "projects": space.projects.as_ref().map(|projects| projects.iter().map(|project| json!({
            "id": project.id, "name": project.name, "source": project.source,
            "workdir": project.workdir, "usage": project.usage(),
        })).collect::<Vec<_>>()),
    })).collect())
}

pub(super) fn selection(spaces: &[Workspace], selected: &[WorkspaceId]) -> Vec<WorkspaceId> {
    spaces
        .iter()
        .filter(|space| space.projects.is_some() && selected.contains(&space.id))
        .map(|space| space.id)
        .collect()
}

pub(super) fn copied_context(preview: &super::io::Preview) -> &str {
    &preview.bundle.chinese_context
}
