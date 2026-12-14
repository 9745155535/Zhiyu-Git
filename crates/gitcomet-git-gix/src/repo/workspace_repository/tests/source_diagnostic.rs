use super::*;

/// Opt-in read-only investigation. Never prints source files or remote URLs.
#[test]
#[ignore = "requires an explicitly selected local diagnostic source"]
fn diagnose_source_snapshot_without_creating_a_copy() {
    let source = std::env::var_os("GITCOMET_DIAGNOSTIC_SOURCE").expect("select a source");
    let source = PathBuf::from(source);
    let repository = crate::test_support::open_repo(&source);
    eprintln!("Git directory: {}", repository.repo().path().display());
    eprintln!(
        "Common Git directory: {}",
        repository.common_dir_impl().display()
    );
    super::super::local_state::Snapshot::capture(&repository, &CancellationToken::new())
        .unwrap_or_else(|error| panic!("source snapshot failed: {error}"));
}
