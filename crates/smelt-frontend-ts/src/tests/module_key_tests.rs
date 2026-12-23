//! Which module a path names, for one compile ([`HirCtx::module_key`]).

use crate::HirCtx;

/// A path keeps its key for the whole compile, also when its file appears
/// meanwhile, and the next compile resolves it again.
#[cfg(unix)]
#[test]
#[expect(clippy::expect_used, reason = "a test fails fast on what it set up")]
fn a_path_names_one_module_for_one_compile() {
    let directory = std::env::temp_dir().join(format!("smelt-module-key-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("directory");
    let real = directory.join("real.ts");
    std::fs::write(&real, "").expect("file");
    let link = directory.join("link.ts").display().to_string();

    let mut ctx = HirCtx::new();
    let missing = ctx.module_key(&link);
    std::os::unix::fs::symlink(&real, &link).expect("link");
    let kept = ctx.module_key(&link);
    let mut next = HirCtx::new();
    let resolved = next.module_key(&link);
    let target = next.module_key(&real.display().to_string());
    std::fs::remove_dir_all(&directory).expect("cleanup");

    assert_eq!(kept, missing, "one compile sees one module");
    assert_eq!(resolved, target, "the next compile follows the new link");
}
