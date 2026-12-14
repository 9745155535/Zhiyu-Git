use gitcomet_core::identity::{ProductBranding, ProductIdentity, ProductLinks};

/// Keep the fork's preferences and instance broker separate from upstream.
/// Updates stay disabled until this fork has its own release feed.
pub fn identity() -> ProductIdentity {
    let mut links = ProductLinks::default();
    links.repository = Some("https://github.com/9745155535/Zhiyu-Git".into());
    links.new_issue = Some("https://github.com/9745155535/Zhiyu-Git/issues/new".into());
    links.releases = Some("https://github.com/9745155535/Zhiyu-Git/releases".into());
    ProductIdentity::builder("枝域 Git", "gitcomet")
        .directory_name("gitcomet-idea")
        .app_id("gitcomet-idea")
        .git_tool_name("gitcomet-idea")
        .macos_bundle_id("io.github.gitcomet-idea")
        .version(env!("CARGO_PKG_VERSION"))
        .branding(
            ProductBranding::new()
                .with_app_icon_png(include_bytes!(
                    "../../../assets/branding/zhiyu-git/app-icon.png"
                ))
                .with_window_icon_png(include_bytes!(
                    "../../../assets/branding/zhiyu-git/window-icon.png"
                ))
                .with_logo_svg(include_bytes!(
                    "../../../assets/branding/zhiyu-git/logo.svg"
                ))
                .with_mark_svg(include_bytes!(
                    "../../../assets/branding/zhiyu-git/mark.svg"
                )),
        )
        .links(links)
        .build()
        .expect("the fork identity is valid")
}
