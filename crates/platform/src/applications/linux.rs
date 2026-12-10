use super::{Catalogue, children};
use oml_core::Application;
use std::{collections::{HashMap, HashSet}, fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}};

pub(super) fn discover() -> Catalogue {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let user_data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| home.as_ref().map(|p| p.join(".local/share")));
    let mut roots = Vec::new();
    if let Some(path) = user_data { roots.push(path.join("applications")); }
    let data_dirs = std::env::var_os("XDG_DATA_DIRS").filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    roots.extend(std::env::split_paths(&data_dirs).filter(|p| p.is_absolute()).map(|p| p.join("applications")));
    // Include exported apps even if a development shell has not imported session data dirs.
    if let Some(home) = home { roots.push(home.join(".local/share/flatpak/exports/share/applications")); }
    roots.extend(["/var/lib/flatpak/exports/share/applications", "/var/lib/snapd/desktop/applications"].map(PathBuf::from));
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(|key| std::env::var(key).ok().filter(|s| !s.is_empty())).unwrap_or_default();
    let locales = locale_variants(&locale);
    let mut catalogue = Catalogue::default();
    let mut seen = HashSet::new();
    let mut visited_roots = HashSet::new();
    for root in roots {
        if root.is_absolute() && visited_roots.insert(root.clone()) {
            scan(&root, &root, 16, &desktops, &locales, &mut seen, &mut catalogue);
        }
    }
    catalogue
}

fn scan(root: &Path, dir: &Path, depth: usize, desktops: &str, locales: &[String], seen: &mut HashSet<String>, catalogue: &mut Catalogue) {
    if depth == 0 { return; }
    for child in children(dir, &mut catalogue.warnings) {
        let path = child.path;
        if child.kind.is_dir() {
            scan(root, &path, depth - 1, desktops, locales, seen, catalogue);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("desktop")
            || !(child.kind.is_file() || (child.kind.is_symlink() && path.is_file())) { continue; }
        let Ok(relative) = path.strip_prefix(root) else { continue };
        let id = relative.to_string_lossy().replace('/', "-");
        // A higher-priority hidden or NoDisplay entry masks the lower-priority one too.
        if !seen.insert(id.clone()) { continue; }
        match fs::read_to_string(&path) {
            Ok(source) => if let Some(app) = parse(&source, &path, &id, desktops, locales) { catalogue.applications.push(app); },
            Err(_) => catalogue.warnings += 1,
        }
    }
}

fn locale_variants(locale: &str) -> Vec<String> {
    let (main, modifier) = locale.split_once('@').unwrap_or((locale, ""));
    let main = main.split('.').next().unwrap_or("");
    let language = main.split('_').next().unwrap_or("");
    let mut variants = Vec::new();
    for part in [main, language] {
        if part.is_empty() || part == "C" || part == "POSIX" { continue; }
        if !modifier.is_empty() { variants.push(format!("{part}@{modifier}")); }
        variants.push(part.to_owned());
    }
    variants.dedup();
    variants
}

fn unescape(raw: &str) -> String {
    let mut result = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' { result.push(c); continue; }
        match chars.next() {
            Some('s') => result.push(' '), Some('n') => result.push('\n'), Some('t') => result.push('\t'), Some('r') => result.push('\r'),
            Some('\\') => result.push('\\'), Some(';') => result.push(';'),
            Some(other) => { result.push('\\'); result.push(other); }, None => result.push('\\'),
        }
    }
    result
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn try_exec(value: &str) -> bool {
    let path = Path::new(value);
    if path.is_absolute() { return executable(path); }
    if path.components().count() != 1 { return false; }
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| executable(&dir.join(path))))
}

fn parse(source: &str, path: &Path, id: &str, desktops: &str, locales: &[String]) -> Option<Application> {
    let mut entries = HashMap::new();
    let mut in_entry = false;
    for line in source.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_entry { break; }
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && !line.starts_with('#')
            && let Some((key, value)) = line.split_once('=')
        {
            entries.insert(key.trim(), value.trim());
        }
    }
    let get = |key| entries.get(key).copied();
    let localized = |key: &str| locales.iter().find_map(|locale| entries.get(format!("{key}[{locale}]").as_str()).copied()).or_else(|| entries.get(key).copied()).map(unescape);
    if get("Type") != Some("Application") || get("Hidden") == Some("true") || get("NoDisplay") == Some("true") { return None; }
    if get("Exec").is_none_or(str::is_empty) && get("DBusActivatable") != Some("true") { return None; }
    if get("TryExec").filter(|s| !s.is_empty()).is_some_and(|s| !try_exec(&unescape(s))) { return None; }
    let matches_desktop = |list: &str| desktops.split(':').filter(|s| !s.is_empty()).any(|desktop| list.split(';').any(|entry| entry == desktop));
    if get("OnlyShowIn").is_some_and(|list| !matches_desktop(list)) || get("NotShowIn").is_some_and(matches_desktop) { return None; }
    let name = localized("Name").filter(|s| !s.trim().is_empty())?;
    let description = localized("GenericName").or_else(|| localized("Comment")).unwrap_or_default();
    let keywords = format!("{} {} {}", id, localized("Keywords").unwrap_or_default(), localized("Comment").unwrap_or_default());
    Some(Application { name, description, keywords, path: path.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Demo\nName[ro]=Demonstrație\nGenericName=Editor\nExec=demo %U\n[Desktop Action Other]\nName=Wrong\n";
    fn parse_entry(source: &str) -> Option<Application> {
        parse(source, Path::new("/tmp/demo.desktop"), "demo.desktop", "COSMIC:GNOME", &locale_variants("ro_RO.UTF-8"))
    }
    #[test]
    fn localizes_and_ignores_action_groups() {
        let app = parse_entry(ENTRY).unwrap();
        assert_eq!(app.name, "Demonstrație");
        assert_eq!(app.description, "Editor");
        assert_eq!(locale_variants("sr_RS.UTF-8@latin"), ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]);
        assert_eq!(unescape(r"A\sB\\C"), "A B\\C");
    }
    #[test]
    fn excludes_hidden_and_unsuitable_entries() {
        for extra in ["Hidden=true", "NoDisplay=true", "OnlyShowIn=KDE;", "NotShowIn=GNOME;", "TryExec=/nonexistent-oml-test-executable"] {
            let source = ENTRY.replace("[Desktop Action Other]", &format!("{extra}\n[Desktop Action Other]"));
            assert!(parse_entry(&source).is_none(), "{extra}");
        }
        assert!(parse_entry(&ENTRY.replace("Type=Application", "Type=Link")).is_none());
    }
    #[test]
    fn higher_priority_hidden_entry_masks_lower_priority_entry() {
        let root = std::env::temp_dir().join(format!("oml-desktop-test-{}", std::process::id()));
        let user = root.join("user"); let system = root.join("system");
        fs::create_dir_all(&user).unwrap(); fs::create_dir_all(system.join("nested")).unwrap();
        fs::write(user.join("nested-demo.desktop"), "[Desktop Entry]\nHidden=true\n").unwrap();
        fs::write(system.join("nested/demo.desktop"), ENTRY).unwrap();
        fs::write(system.join("other.desktop"), ENTRY).unwrap();
        let mut catalogue = Catalogue::default(); let mut seen = HashSet::new();
        for dir in [&user, &system] { scan(dir, dir, 16, "GNOME", &[], &mut seen, &mut catalogue); }
        assert_eq!(catalogue.applications.len(), 1);
        assert_eq!(catalogue.applications[0].path, system.join("other.desktop"));
        fs::remove_dir_all(root).unwrap();
    }
}

/// Icon belongs to the main desktop entry, not one of its action groups.
pub(super) fn icon_name(path: &Path) -> Option<String> {
    let source = fs::read_to_string(path).ok()?;
    icon_name_from_source(&source)
}

fn icon_name_from_source(source: &str) -> Option<String> {
    let mut in_entry = false;
    for line in source.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_entry { break; }
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some((key, value)) = line.split_once('=') && key.trim() == "Icon" {
            return Some(unescape(value.trim())).filter(|name| !name.is_empty());
        }
    }
    None
}

#[cfg(test)]
mod icon_tests {
    use super::*;
    #[test]
    fn reads_main_icon_only() {
        assert_eq!(icon_name_from_source("[Desktop Entry]\nIcon=example\n[Desktop Action A]\nIcon=other"), Some("example".into()));
        assert_eq!(icon_name_from_source("[Desktop Entry]\nName=Example\n[Desktop Action A]\nIcon=other"), None);
    }
}
