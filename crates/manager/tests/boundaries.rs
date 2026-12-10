use std::process::Command;

fn tree(package: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["tree", "--offline", "-p", package, "-e", "normal", "--prefix", "none", "--format", "{p}"])
        .output().expect("cargo tree must run");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    String::from_utf8(result.stdout).expect("UTF-8 cargo tree")
}

fn contains_package(tree: &str, name: &str) -> bool {
    tree.lines().any(|line| line.split_whitespace().next() == Some(name))
}

#[test]
fn desktop_executables_have_independent_dependency_graphs() {
    let launcher = tree("one-more-launcher");
    let manager = tree("one-more-launcher-manager");
    for common in ["oml-config", "oml-ipc", "oml-design-system", "oml-plugin-config", "oml-plugin-sdk"] {
        assert!(contains_package(&launcher, common));
        assert!(contains_package(&manager, common));
    }
    for required in ["oml-plugin-sdk", "oml-plugin-runtime"] {
        assert!(contains_package(&launcher, required));
    }
    for forbidden in ["one-more-launcher-manager", "oml-plugin-installer", "reqwest", "wgpu", "iced_wgpu"] {
        assert!(!contains_package(&launcher, forbidden), "resident dependency: {forbidden}");
    }
    for forbidden in ["one-more-launcher", "oml-platform", "oml-core", "oml-plugin-runtime", "tray-icon", "global-hotkey", "wgpu", "iced_wgpu"] {
        assert!(!contains_package(&manager, forbidden), "manager dependency: {forbidden}");
    }
}
