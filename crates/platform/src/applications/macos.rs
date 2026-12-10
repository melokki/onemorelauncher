use super::{Catalogue, children};
use oml_core::Application;
use plist::Value;
use std::{collections::HashSet, path::{Path, PathBuf}};

pub(super) fn discover() -> Catalogue {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME") { roots.push(PathBuf::from(home).join("Applications")); }
    roots.extend(["/Applications", "/System/Applications", "/System/Library/CoreServices/Applications", "/Network/Applications"].map(PathBuf::from));
    let mut catalogue = Catalogue::default();
    let mut seen = HashSet::new();
    for root in roots { visit(&root, 4, &mut seen, &mut catalogue); }
    catalogue
}

fn visit(root: &Path, depth: usize, seen: &mut HashSet<String>, catalogue: &mut Catalogue) {
    if depth == 0 || !root.is_absolute() { return; }
    for child in children(root, &mut catalogue.warnings) {
        let path = child.path;
        if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with('.')) { continue; }
        let bundle = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
        if bundle && (child.kind.is_dir() || (child.kind.is_symlink() && path.is_dir())) {
            match read_bundle(&path) {
                Ok(Some((id, app))) => if seen.insert(id) { catalogue.applications.push(app); },
                Ok(None) => {},
                Err(_) => catalogue.warnings += 1,
            }
        } else if child.kind.is_dir() && !bundle {
            visit(&path, depth - 1, seen, catalogue);
        }
    }
}

fn read_bundle(path: &Path) -> Result<Option<(String, Application)>, plist::Error> {
    let info = Value::from_file(path.join("Contents/Info.plist"))?;
    let Some(info) = info.as_dictionary() else { return Ok(None) };
    if info.get("LSBackgroundOnly").and_then(Value::as_boolean) == Some(true) { return Ok(None); }
    let string = |key| info.get(key).and_then(Value::as_string).filter(|s| !s.trim().is_empty());
    if string("CFBundleIdentifier").is_some_and(|id| id.eq_ignore_ascii_case("local.one-more-launcher.manager")) { return Ok(None); }
    if string("CFBundlePackageType").is_some_and(|kind| kind != "APPL") { return Ok(None); }
    let filename = path.file_stem().and_then(|name| name.to_str()).unwrap_or("Application");
    let name = string("CFBundleDisplayName").or_else(|| string("CFBundleName")).unwrap_or(filename).to_owned();
    let id = string("CFBundleIdentifier").map(str::to_lowercase).unwrap_or_else(|| path.canonicalize().unwrap_or_else(|_| path.to_owned()).to_string_lossy().into_owned());
    let keywords = format!("{filename} {}", string("CFBundleIdentifier").unwrap_or(""));
    Ok(Some((id, Application { name, description: String::new(), keywords, path: path.to_owned() })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_xml_and_binary_plists_and_skips_background_apps() {
        let root = std::env::temp_dir().join(format!("oml-bundle-test-{}", std::process::id())).join("Demo.app");
        let contents = root.join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        let path = contents.join("Info.plist");
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleDisplayName".into(), Value::String("Demo Display".into()));
        info.insert("CFBundleIdentifier".into(), Value::String("org.example.demo".into()));
        let value = Value::Dictionary(info.clone());
        value.to_file_xml(&path).unwrap();
        let app = read_bundle(&root).unwrap().unwrap().1;
        assert_eq!(app.name, "Demo Display");
        assert!(app.description.is_empty());
        assert!(app.keywords.contains("org.example.demo"));
        value.to_file_binary(&path).unwrap();
        assert_eq!(read_bundle(&root).unwrap().unwrap().0, "org.example.demo");
        info.insert("CFBundleIdentifier".into(), Value::String("local.one-more-launcher.manager".into()));
        Value::Dictionary(info.clone()).to_file_xml(&path).unwrap();
        assert!(read_bundle(&root).unwrap().is_none());
        info.insert("CFBundleIdentifier".into(), Value::String("org.example.demo".into()));
        info.insert("LSBackgroundOnly".into(), Value::Boolean(true));
        Value::Dictionary(info).to_file_binary(&path).unwrap();
        assert!(read_bundle(&root).unwrap().is_none());
        std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }
}
