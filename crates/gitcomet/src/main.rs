// Local trial builds are GUI applications too. CLI diagnostics still accept
// redirected standard handles; only the test harness uses a console subsystem.
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

#[cfg(not(feature = "perf-alloc"))]
use rustfs_mimalloc::MiMalloc;

/// This covers Rust only. tree-sitter is C and calls `malloc`, which resolves to
/// libc unless it is told otherwise, so it needs pointing at mimalloc separately
/// -- but *not* from here. `gitcomet-ui-gpui` does it from the lazy initialisers
/// that front every parser and query it builds, which covers every binary and
/// every test rather than this one entry point. See
/// `gitcomet_tree_sitter_alloc::install_mimalloc_allocator`.
#[global_allocator]
#[cfg(not(feature = "perf-alloc"))]
static GLOBAL: MiMalloc = MiMalloc;

#[cfg(feature = "perf-alloc")]
#[global_allocator]
static GLOBAL: &gitcomet_ui_gpui::perf_alloc::PerfTrackingAllocator =
    &gitcomet_ui_gpui::perf_alloc::TRACKING_MIMALLOC;

mod fork_identity;

fn main() -> ! {
    gitcomet_app::App::new()
        .identity(fork_identity::identity())
        .run()
}
