//! A newly named space must reach disk before its first Git checkout is made.
use super::super::{StoredSession, WorkspaceId, default_session_file_path, load_stored};
use gitcomet_core::services::CancellationToken;
use std::io;

pub fn workspace_configuration_file() -> Option<std::path::PathBuf> {
    default_session_file_path()
}

/// Blocking, for a worker. A missing persistence location is the deliberately
/// temporary/test mode. A configured but unsaved workspace is never temporary.
pub fn require_saved_workspace(
    workspace: WorkspaceId,
    cancellation: &CancellationToken,
) -> io::Result<()> {
    check_cancelled(cancellation)?;
    let Some(path) = default_session_file_path() else {
        return Ok(());
    };
    match load_stored(&path)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?
    {
        StoredSession::Read { file, .. }
            if file
                .workspaces
                .as_ref()
                .is_some_and(|spaces| spaces.iter().any(|saved| saved.id == workspace)) =>
        {
            return Ok(());
        }
        StoredSession::Unreadable { .. } => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Workspace configuration cannot be read: {}", path.display()),
            ));
        }
        _ => {}
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        format!(
            "Workspace configuration has not been saved. Check write access and retry: {}",
            path.display()
        ),
    ))
}

fn check_cancelled(cancellation: &CancellationToken) -> io::Result<()> {
    if cancellation.is_cancelled() {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Workspace preparation was cancelled",
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{
        TestSessionFilePathGuard, Workspace, persist_workspaces_to_path,
        push_test_session_file_path_override,
    };

    #[test]
    fn workspace_save_gate_accepts_the_durable_workspace_and_respects_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("中文 配置/session.json");
        let _guard: TestSessionFilePathGuard =
            push_test_session_file_path_override(Some(path.clone()));
        let workspace = Workspace::native("功能开发 🧪");
        let id = workspace.id;
        persist_workspaces_to_path(&[workspace], &path).unwrap();
        require_saved_workspace(id, &CancellationToken::new()).unwrap();
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert_eq!(
            require_saved_workspace(id, &cancelled).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn workspace_save_gate_rejects_missing_membership_or_bad_configuration_without_creating_git_files()
     {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("session.json");
        let _guard = push_test_session_file_path_override(Some(path.clone()));
        let workspace = Workspace::native("尚未保存的空间");
        persist_workspaces_to_path(&[Workspace::native("另一空间")], &path).unwrap();
        assert_eq!(
            require_saved_workspace(workspace.id, &CancellationToken::new())
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        std::fs::write(&path, b"invalid JSON").unwrap();
        assert_eq!(
            require_saved_workspace(workspace.id, &CancellationToken::new())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert!(!temp.path().join("workspaces").exists());
        let _temporary = push_test_session_file_path_override(None);
        require_saved_workspace(workspace.id, &CancellationToken::new()).unwrap();
        assert!(!temp.path().join("workspaces").exists());
    }
}
