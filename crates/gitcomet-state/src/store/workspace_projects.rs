//! Prepare an independent workspace checkout without switching the source.
use super::AppStore;
use crate::session::workspace_recovery::{
    WorkspaceProjectReceipt, WorkspaceReceiptState, write_receipt,
};
use crate::session::{WorkspaceCopyLocation, WorkspaceId, WorkspaceProject};
use gitcomet_core::{
    error::{Error, ErrorKind},
    path_utils::canonicalize_or_original,
    services::{CancellationToken, Result, WorktreeCheckout},
};
use std::path::{Path, PathBuf};
mod location;
mod recovery;
pub use recovery::*;

pub struct WorkspaceProjectRequest {
    pub source: PathBuf,
    pub name: String,
    /// Both forms create committed-only copies and leave source changes there.
    pub branch: Option<String>,
    pub create_branch: bool,
}

#[derive(Debug)]
pub enum WorkspacePreparationFailure {
    Save(std::io::Error),
    Git(Box<Error>),
}
impl std::fmt::Display for WorkspacePreparationFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Save(error) => write!(formatter, "{error}"),
            Self::Git(error) => write!(formatter, "{error}"),
        }
    }
}
impl std::error::Error for WorkspacePreparationFailure {}
fn refused(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Backend(message.into()))
}

impl AppStore {
    /// Registering an original directory does not create a copy or change Git.
    pub fn prepare_original_workspace_project(
        &self,
        request: &WorkspaceProjectRequest,
        cancellation: &CancellationToken,
    ) -> Result<WorkspaceProject> {
        self.validate_workspace_project_source(&request.source, cancellation)?;
        if request.branch.is_some() || request.create_branch {
            return Err(refused(
                "Add the original directory first, then use the branch picker to switch branches",
            ));
        }
        let repository = self
            .backend
            .open_cancellable(&request.source, cancellation)?;
        let mut project =
            WorkspaceProject::existing(canonicalize_or_original(repository.spec().workdir.clone()));
        project.usage = Some(crate::session::WorkspaceProjectUsage::Original);
        if !request.name.trim().is_empty() {
            project.name = request.name.trim().to_owned();
        }
        project.branch = project_current_branch(repository.as_ref(), cancellation)?;
        project.head = repository.head_commit_id()?.map(|head| head.to_string());
        Ok(project)
    }

    pub fn validate_workspace_project_source(
        &self,
        source: &Path,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        cancellation.check_cancelled()?;
        let repository = self.backend.open_cancellable(source, cancellation)?;
        if repository.repository_mode()? != gitcomet_core::domain::RepositoryMode::WorkingTree {
            return Err(refused("A workspace project must have a working directory"));
        }
        Ok(())
    }

    pub fn prepare_saved_workspace_project(
        &self,
        workspace: WorkspaceId,
        request: &WorkspaceProjectRequest,
        receipt_root: &Path,
        cancellation: &CancellationToken,
        replaces: Option<&WorkspaceProject>,
    ) -> std::result::Result<WorkspaceProject, WorkspacePreparationFailure> {
        self.prepare_saved_workspace_project_at(
            workspace,
            request,
            receipt_root,
            None,
            cancellation,
            replaces,
        )
    }

    /// An optional location affects this new checkout only. Durable receipts
    /// always remain in receipt_root, even after this preference changes.
    pub fn prepare_saved_workspace_project_at(
        &self,
        workspace: WorkspaceId,
        request: &WorkspaceProjectRequest,
        receipt_root: &Path,
        location: Option<&WorkspaceCopyLocation>,
        cancellation: &CancellationToken,
        replaces: Option<&WorkspaceProject>,
    ) -> std::result::Result<WorkspaceProject, WorkspacePreparationFailure> {
        crate::session::workspace_recovery::require_saved_workspace(workspace, cancellation)
            .map_err(WorkspacePreparationFailure::Save)?;
        self.prepare_workspace_project_replacing_at(
            workspace,
            request,
            receipt_root,
            location,
            cancellation,
            replaces,
        )
        .map_err(|error| WorkspacePreparationFailure::Git(Box::new(error)))
    }

    pub fn prepare_workspace_project(
        &self,
        workspace: WorkspaceId,
        request: &WorkspaceProjectRequest,
        receipt_root: &Path,
        cancellation: &CancellationToken,
    ) -> Result<WorkspaceProject> {
        self.prepare_workspace_project_at(workspace, request, receipt_root, None, cancellation)
    }

    pub fn prepare_workspace_project_at(
        &self,
        workspace: WorkspaceId,
        request: &WorkspaceProjectRequest,
        receipt_root: &Path,
        location: Option<&WorkspaceCopyLocation>,
        cancellation: &CancellationToken,
    ) -> Result<WorkspaceProject> {
        self.prepare_workspace_project_replacing_at(
            workspace,
            request,
            receipt_root,
            location,
            cancellation,
            None,
        )
    }

    pub fn prepare_workspace_project_replacing(
        &self,
        workspace: WorkspaceId,
        request: &WorkspaceProjectRequest,
        receipt_root: &Path,
        cancellation: &CancellationToken,
        replaces: Option<&WorkspaceProject>,
    ) -> Result<WorkspaceProject> {
        self.prepare_workspace_project_replacing_at(
            workspace,
            request,
            receipt_root,
            None,
            cancellation,
            replaces,
        )
    }

    pub fn prepare_workspace_project_replacing_at(
        &self,
        workspace: WorkspaceId,
        request: &WorkspaceProjectRequest,
        receipt_root: &Path,
        location: Option<&WorkspaceCopyLocation>,
        cancellation: &CancellationToken,
        replaces: Option<&WorkspaceProject>,
    ) -> Result<WorkspaceProject> {
        cancellation.check_cancelled()?;
        let seed = canonicalize_or_original(request.source.clone());
        if replaces
            .is_some_and(|original| canonicalize_or_original(original.workdir.clone()) != seed)
        {
            return Err(refused(
                "Replacement must prepare an independent checkout of the original project",
            ));
        }
        let source = match replaces {
            Some(original) => original.source.clone(),
            None => project_source(&seed, receipt_root)?,
        };
        let repo = self.backend.open_cancellable(&seed, cancellation)?;
        let gate = super::mutation_gate::for_repo(repo.as_ref());
        let _mutation = gate.write().unwrap_or_else(|error| error.into_inner());
        cancellation.check_cancelled()?;
        let mut project = WorkspaceProject::existing(source);
        if !request.name.trim().is_empty() {
            project.name = request.name.trim().to_owned();
        }
        if let Some(original) = replaces {
            project.id = original.id;
            project.name.clone_from(&original.name);
        }
        project.branch = project_current_branch(repo.as_ref(), cancellation)?;
        project.head = repo.head_commit_id()?.map(|head| head.to_string());
        let branch = request.branch.as_deref().map(str::trim);
        if (request.create_branch && branch.is_none())
            || branch
                .is_some_and(|branch| !gitcomet_core::branch_name::is_valid_branch_name(branch))
        {
            return Err(refused("Enter a valid local branch name"));
        }
        let directories = location::prepare_directories(
            receipt_root,
            location,
            workspace,
            &project,
            repo.as_ref(),
        )?;
        let checkout = branch.map(|branch| {
            if request.create_branch {
                WorktreeCheckout::NewBranch {
                    name: branch.to_owned(),
                    start: None,
                }
            } else {
                WorktreeCheckout::Existing {
                    reference: branch.to_owned(),
                }
            }
        });
        project.workdir = directories.destination;
        if let Some(branch) = branch {
            project.branch = Some(branch.to_owned());
        }
        project.managed = true;
        project.independent = true;
        project.usage = Some(crate::session::WorkspaceProjectUsage::Independent);
        let mut receipt = WorkspaceProjectReceipt::new(
            workspace,
            directories.checkout,
            project,
            replaces.cloned(),
        );
        if let Some(layout) = directories.layout {
            receipt = receipt.at(layout);
        }
        receipt.seed = Some(seed);
        cancellation.check_cancelled()?;
        write_receipt(&directories.receipt_root, &receipt)?;
        self.finish_workspace_copy(
            repo.as_ref(),
            checkout,
            &directories.receipt_root,
            receipt,
            cancellation,
        )
    }

    fn finish_workspace_copy(
        &self,
        repo: &dyn gitcomet_core::services::GitRepository,
        checkout: Option<WorktreeCheckout>,
        receipt_root: &Path,
        mut receipt: WorkspaceProjectReceipt,
        cancellation: &CancellationToken,
    ) -> Result<WorkspaceProject> {
        let mut phase = "create_copy";
        let mut project = receipt.project.clone();
        let result: Result<WorkspaceProject> = (|| {
            if let Some(checkout) = checkout {
                repo.clone_workspace_repository(&project.workdir, &checkout, cancellation)?;
            } else {
                repo.clone_workspace_repository_head(&project.workdir, cancellation)?;
            }
            phase = "verify_copy";
            self.verify_workspace_copy(&mut project, cancellation)?;
            receipt.project = project.clone();
            phase = "save_copy_record";
            crate::session::workspace_recovery::write_independent_identity(receipt_root, &receipt)?;
            receipt.state = WorkspaceReceiptState::Prepared;
            write_receipt(receipt_root, &receipt)?;
            Ok(project)
        })();
        if let Err(error) = &result {
            receipt.failure = Some(crate::session::workspace_recovery::WorkspaceCopyFailure {
                phase: phase.to_owned(),
                message: error.to_string(),
            });
            if let Err(record_error) = write_receipt(receipt_root, &receipt) {
                return Err(refused(format!(
                    "{error}\nCould not save project-copy failure details: {record_error}"
                )));
            }
        }
        result
    }

    fn verify_workspace_copy(
        &self,
        project: &mut WorkspaceProject,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let destination = &project.workdir;
        let prepared = self.backend.open(destination)?;
        let common = prepared
            .common_dir()
            .ok_or_else(|| refused("Recovery repository identity is unavailable"))?;
        if canonicalize_or_original(common) != destination.join(".git")
            || canonicalize_or_original(prepared.spec().workdir.clone()) != *destination
            || destination
                .join(".git/objects/info/alternates")
                .try_exists()?
        {
            return Err(refused(
                "The prepared project still shares Git storage with another repository",
            ));
        }
        let actual = project_current_branch(prepared.as_ref(), cancellation)?;
        if actual != project.branch {
            return Err(refused(format!(
                "Created project copy did not select the expected branch: {}",
                destination.display()
            )));
        }
        project.head = prepared.head_commit_id()?.map(|head| head.to_string());
        let status = prepared.status(cancellation)?;
        if !status.staged.is_empty() || !status.unstaged.is_empty() {
            return Err(refused(
                "The new project checkout is not clean. Its directory has been kept for inspection",
            ));
        }
        Ok(())
    }
}

fn project_current_branch(
    repo: &dyn gitcomet_core::services::GitRepository,
    cancellation: &CancellationToken,
) -> Result<Option<String>> {
    let branch = repo.current_branch(cancellation)?;
    Ok((!branch.is_empty() && branch != "HEAD").then_some(branch))
}

fn project_source(seed: &Path, receipt_root: &Path) -> Result<PathBuf> {
    use crate::session::workspace_recovery::{
        canonical_path, independent_source, read_receipt, receipt_path,
        validate_independent_identity,
    };
    if let Some(source) = independent_source(receipt_root, seed)? {
        return Ok(source);
    }
    let root = canonicalize_or_original(receipt_root.to_path_buf());
    if !seed.starts_with(&root) {
        return Ok(seed.to_path_buf());
    }
    let root = canonical_path(&root)?;
    let document = read_receipt(&root, &receipt_path(&root, seed)?)?;
    if document.receipt.project.independent {
        validate_independent_identity(&root, &document.receipt)?;
    }
    Ok(document.receipt.project.source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, sync::Arc};
    fn git(path: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }
    #[test]
    fn independent_branch_combinations_preserve_dirty_source_and_each_others_files() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("原始 项目");
        std::fs::create_dir(&source).unwrap();
        git(&source, &["init", "-q", "-b", "dev"]);
        git(&source, &["config", "user.name", "Test"]);
        git(&source, &["config", "user.email", "test@example.invalid"]);
        git(&source, &["config", "commit.gpgsign", "false"]);
        git(&source, &["config", "core.autocrlf", "false"]);
        std::fs::write(source.join("文件.txt"), "base\n").unwrap();
        git(&source, &["add", "."]);
        git(&source, &["commit", "-qm", "base"]);
        git(&source, &["branch", "功能/审批"]);
        std::fs::write(source.join("文件.txt"), "source staged\n").unwrap();
        git(&source, &["add", "."]);
        std::fs::write(source.join("文件.txt"), "source unstaged\n").unwrap();
        let source_index = std::fs::read(source.join(".git/index")).unwrap();
        let source_head = git(&source, &["rev-parse", "HEAD"]);
        let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        let request = |branch: &str, create_branch| WorkspaceProjectRequest {
            source: source.clone(),
            name: "中文后端".into(),
            branch: Some(branch.into()),
            create_branch,
        };
        let root = temp.path().join("工作空间 文件");
        let feature = store
            .prepare_workspace_project(
                WorkspaceId::new(),
                &request("功能/审批", false),
                &root,
                &CancellationToken::new(),
            )
            .unwrap();
        let hotfix = store
            .prepare_workspace_project(
                WorkspaceId::new(),
                &request("hotfix/超时", true),
                &root,
                &CancellationToken::new(),
            )
            .unwrap();
        assert_ne!(feature.workdir, hotfix.workdir);
        assert_eq!(
            git(&feature.workdir, &["branch", "--show-current"]),
            "功能/审批"
        );
        assert_eq!(
            git(&hotfix.workdir, &["branch", "--show-current"]),
            "hotfix/超时"
        );
        std::fs::write(feature.workdir.join("文件.txt"), "feature edit\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(hotfix.workdir.join("文件.txt")).unwrap(),
            "base\n"
        );
        assert_eq!(
            std::fs::read_to_string(source.join("文件.txt")).unwrap(),
            "source unstaged\n"
        );
        assert_eq!(
            std::fs::read(source.join(".git/index")).unwrap(),
            source_index
        );
        assert_eq!(git(&source, &["branch", "--show-current"]), "dev");
        assert_eq!(git(&source, &["rev-parse", "HEAD"]), source_head);
        assert!(feature.managed && hotfix.managed);
        let daily = store
            .prepare_workspace_project(
                WorkspaceId::new(),
                &request("dev", false),
                &root,
                &CancellationToken::new(),
            )
            .unwrap();
        let second_daily = store
            .prepare_workspace_project(
                WorkspaceId::new(),
                &WorkspaceProjectRequest {
                    source: source.clone(),
                    name: "另一个日常空间".into(),
                    branch: None,
                    create_branch: false,
                },
                &root,
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(daily.independent && second_daily.independent);
        assert_ne!(daily.workdir, second_daily.workdir);
        assert_ne!(daily.workdir, source);
        assert_eq!(git(&daily.workdir, &["branch", "--show-current"]), "dev");
        assert_eq!(
            git(&second_daily.workdir, &["branch", "--show-current"]),
            "dev"
        );
        assert_eq!(git(&daily.workdir, &["show", ":文件.txt"]), "base");
        assert_eq!(
            std::fs::read_to_string(second_daily.workdir.join("文件.txt")).unwrap(),
            "base\n"
        );
        let second_index = std::fs::read(second_daily.workdir.join(".git/index")).unwrap();
        std::fs::write(daily.workdir.join("文件.txt"), "private daily\n").unwrap();
        git(&daily.workdir, &["add", "."]);
        git(&daily.workdir, &["commit", "-qm", "private daily"]);
        assert_eq!(
            git(&second_daily.workdir, &["rev-parse", "HEAD"]),
            source_head
        );
        assert_eq!(
            std::fs::read(second_daily.workdir.join(".git/index")).unwrap(),
            second_index
        );
        assert_eq!(
            std::fs::read(source.join(".git/index")).unwrap(),
            source_index
        );
        assert!(
            store
                .prepare_workspace_project(
                    WorkspaceId::new(),
                    &request("--bad", true),
                    &root,
                    &CancellationToken::new()
                )
                .is_err()
        );
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(
            store
                .prepare_workspace_project(
                    WorkspaceId::new(),
                    &request("cancelled", true),
                    &root,
                    &cancelled
                )
                .is_err()
        );
        assert!(git(&source, &["branch", "--list", "cancelled"]).is_empty());
        store.shutdown_for_test().recv().unwrap();
    }

    #[test]
    fn clean_copy_of_legacy_checkout_keeps_source_changes_and_original_provenance() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("original");
        std::fs::create_dir(&source).unwrap();
        git(&source, &["init", "-q", "-b", "dev"]);
        git(&source, &["config", "user.name", "Test"]);
        git(&source, &["config", "user.email", "test@example.invalid"]);
        git(&source, &["config", "commit.gpgsign", "false"]);
        git(&source, &["config", "core.autocrlf", "false"]);
        std::fs::write(source.join("file.txt"), "base\n").unwrap();
        git(&source, &["add", "."]);
        git(&source, &["commit", "-qm", "base"]);
        let legacy = temp.path().join("legacy");
        git(
            &source,
            &["worktree", "add", "-b", "feature", legacy.to_str().unwrap()],
        );
        std::fs::write(legacy.join("file.txt"), "staged\n").unwrap();
        git(&legacy, &["add", "."]);
        std::fs::write(legacy.join("file.txt"), "unstaged\n").unwrap();
        std::fs::write(legacy.join("未跟踪.txt"), "keep\n").unwrap();
        let index = git(&legacy, &["show", ":file.txt"]);
        let mut original = WorkspaceProject::existing(legacy.clone());
        original.source = source.clone();
        let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        let root = temp.path().join("managed");
        let migrated = store
            .prepare_workspace_project_replacing(
                WorkspaceId::new(),
                &WorkspaceProjectRequest {
                    source: legacy.clone(),
                    name: "ignored rename".into(),
                    branch: None,
                    create_branch: false,
                },
                &root,
                &CancellationToken::new(),
                Some(&original),
            )
            .unwrap();
        assert_eq!(migrated.source, source);
        assert_eq!(migrated.id, original.id);
        assert_eq!(migrated.name, original.name);
        assert_eq!(git(&migrated.workdir, &["show", ":file.txt"]), "base");
        assert_eq!(
            std::fs::read_to_string(migrated.workdir.join("file.txt")).unwrap(),
            "base\n"
        );
        assert!(!migrated.workdir.join("未跟踪.txt").exists());
        assert!(git(&migrated.workdir, &["status", "--porcelain"]).is_empty());
        assert_eq!(
            std::fs::read_to_string(legacy.join("未跟踪.txt")).unwrap(),
            "keep\n"
        );
        assert_eq!(git(&legacy, &["show", ":file.txt"]), index);
        assert_eq!(
            std::fs::read_to_string(legacy.join("file.txt")).unwrap(),
            "unstaged\n"
        );
        let copied = store
            .prepare_workspace_project(
                WorkspaceId::new(),
                &WorkspaceProjectRequest {
                    source: migrated.workdir.clone(),
                    name: "copied".into(),
                    branch: None,
                    create_branch: false,
                },
                &root,
                &CancellationToken::new(),
            )
            .unwrap();
        assert_eq!(copied.source, source);
        assert_ne!(copied.workdir, migrated.workdir);
        assert_eq!(git(&copied.workdir, &["show", ":file.txt"]), "base");
        store.shutdown_for_test().recv().unwrap();
    }
}
