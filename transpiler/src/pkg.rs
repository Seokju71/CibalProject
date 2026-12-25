use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub dir: PathBuf,
    pub name: String,
    pub version: String,
    pub entry: String,
    pub dependencies: HashMap<String, PathBuf>,
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')) {
        if t.len() >= 2 {
            return t[1..t.len() - 1].to_string();
        }
    }
    t.to_string()
}

pub fn parse_manifest(dir: &Path, text: &str) -> Manifest {
    let mut m = Manifest {
        dir: dir.to_path_buf(),
        name: dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("app")
            .to_string(),
        version: "0.1.0".into(),
        entry: "src/main.cib".into(),
        dependencies: HashMap::new(),
    };

    let mut section = String::new();
    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((k_raw, v_raw)) = line.split_once('=') else {
            continue;
        };
        let key = k_raw.trim();
        let val = v_raw.trim();
        match section.as_str() {
            "package" => match key {
                "name" => m.name = unquote(val),
                "version" => m.version = unquote(val),
                "entry" => m.entry = unquote(val),
                _ => {}
            },
            "dependencies" => {
                // Supports `foo = "../foo"` and `foo = { path = "../foo" }`
                let dep_path_str = if val.starts_with('{') && val.ends_with('}') {
                    let inner = &val[1..val.len() - 1];
                    inner
                        .split(',')
                        .find_map(|pair| {
                            let (pk, pv) = pair.split_once('=')?;
                            if pk.trim() == "path" {
                                Some(unquote(pv))
                            } else {
                                None
                            }
                        })
                } else {
                    Some(unquote(val))
                };
                if let Some(p) = dep_path_str {
                    m.dependencies.insert(key.to_string(), dir.join(p));
                }
            }
            _ => {}
        }
    }
    m
}

pub fn find_manifest(start_dir: &Path) -> Option<Manifest> {
    let mut cur = Some(start_dir);
    for _ in 0..8 {
        if let Some(dir) = cur {
            let cand = dir.join("cibal.toml");
            if cand.exists() {
                if let Ok(text) = fs::read_to_string(&cand) {
                    return Some(parse_manifest(dir, &text));
                }
            }
            cur = dir.parent();
        } else {
            break;
        }
    }
    None
}

pub fn resolve_dependency_import(base_dir: &Path, import_name: &str) -> Option<PathBuf> {
    let manifest = find_manifest(base_dir)?;
    let (dep_key, sub_opt) = match import_name.split_once('/') {
        Some((k, rest)) => (k, Some(rest)),
        None => (import_name, None),
    };
    let dep_dir = manifest.dependencies.get(dep_key)?;
    let candidates = match sub_opt {
        Some(sub) => vec![
            dep_dir.join("src").join(format!("{}.cib", sub)),
            dep_dir.join(format!("{}.cib", sub)),
        ],
        None => vec![
            dep_dir.join("src").join("lib.cib"),
            dep_dir.join("lib.cib"),
            dep_dir.join(format!("{}.cib", dep_key)),
        ],
    };
    candidates.into_iter().find(|p| p.exists())
}

pub fn init_project(target_dir: &Path) -> Result<(), String> {
    let pkg_name = target_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("cibal_app");
    let src_dir = target_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| e.to_string())?;

    let toml_path = target_dir.join("cibal.toml");
    if toml_path.exists() {
        return Err(format!("{} already exists", toml_path.display()));
    }
    let toml = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nentry = \"src/main.cib\"\n\n[dependencies]\n# helper = {{ path = \"../helper\" }}\n",
        pkg_name
    );
    fs::write(&toml_path, toml).map_err(|e| e.to_string())?;

    let main_path = src_dir.join("main.cib");
    if !main_path.exists() {
        let main_src = format!(
            "fn main() -> i32 {{\n    println(\"hello from {}\");\n    return 0;\n}}\n",
            pkg_name
        );
        fs::write(&main_path, main_src).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_and_dependencies() {
        let text = r#"
[package]
name = "synth"
version = "0.2.0"
entry = "src/app.cib"

[dependencies]
dsp_extra = { path = "../dsp_extra" }
utils = "../utils"
"#;
        let m = parse_manifest(Path::new("/tmp/proj"), text);
        assert_eq!(m.name, "synth");
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.entry, "src/app.cib");
        assert_eq!(
            m.dependencies.get("dsp_extra"),
            Some(&PathBuf::from("/tmp/proj/../dsp_extra"))
        );
        assert_eq!(
            m.dependencies.get("utils"),
            Some(&PathBuf::from("/tmp/proj/../utils"))
        );
    }
}
