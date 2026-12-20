//! Architecture rules: layer direction, technology kept out of inner layers, unsafe policy and
//! file size caps. Each rule fails naming what is wrong and where.

#![allow(
    clippy::unwrap_used,
    reason = "a broken workspace must stop the check loudly"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const RULES: &[(&str, &[&str])] = &[
    ("rustymem-domain", &[]),
    ("rustymem-application", &["rustymem-domain"]),
    (
        "rustymem-infrastructure",
        &["rustymem-domain", "rustymem-application"],
    ),
    (
        "rustymem-presentation",
        &["rustymem-domain", "rustymem-application"],
    ),
    (
        "rustymem-db",
        &[
            "rustymem-domain",
            "rustymem-application",
            "rustymem-infrastructure",
            "rustymem-presentation",
        ],
    ),
    ("architecture-tests", &[]),
];

const INNER: &[&str] = &["rustymem-domain", "rustymem-application"];

const FORBIDDEN_IN_INNER: &[&str] = &[
    "rusqlite",
    "keyring",
    "clap",
    "serde",
    "serde_json",
    "directories",
    "tokio",
    "reqwest",
];

const OUTER_CRATE_PATHS: &[&str] = &[
    "rustymem_infrastructure",
    "rustymem_presentation",
    "rusqlite::",
    "keyring::",
    "clap::",
    "serde",
];

const FILE_CAP: usize = 400;

const FROZEN_OVERSIZE: &[&str] = &[];

struct Package {
    name: String,
    dir: PathBuf,
    dependencies: Vec<String>,
}

/// Reads the workspace packages and their normal dependencies from `cargo metadata`.
fn workspace() -> Vec<Package> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(output.status.success(), "cargo metadata failed");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    json["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|package| Package {
            name: package["name"].as_str().unwrap().to_owned(),
            dir: Path::new(package["manifest_path"].as_str().unwrap())
                .parent()
                .unwrap()
                .to_path_buf(),
            dependencies: package["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|dependency| dependency["kind"].is_null())
                .map(|dependency| dependency["name"].as_str().unwrap().to_owned())
                .collect(),
        })
        .collect()
}

/// Allowed workspace dependencies of a package, or `None` when it has no rule.
fn allowed(name: &str) -> Option<&'static [&'static str]> {
    RULES
        .iter()
        .find(|(package, _)| *package == name)
        .map(|(_, allowed)| *allowed)
}

/// Packages without a layer rule.
fn undeclared(packages: &[Package]) -> Vec<String> {
    packages
        .iter()
        .filter(|package| allowed(&package.name).is_none())
        .map(|package| package.name.clone())
        .collect()
}

/// Workspace dependencies that point outward or sideways.
fn wrong_direction(packages: &[Package]) -> Vec<String> {
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    let mut found = Vec::new();
    for package in packages {
        let permitted = allowed(&package.name).unwrap_or(&[]);
        for dependency in &package.dependencies {
            if names.contains(&dependency.as_str()) && !permitted.contains(&dependency.as_str()) {
                found.push(format!("{} -> {dependency}", package.name));
            }
        }
    }
    found
}

/// Technology crates declared by inner layers.
fn technology_in_inner(packages: &[Package]) -> Vec<String> {
    packages
        .iter()
        .filter(|package| INNER.contains(&package.name.as_str()))
        .flat_map(|package| {
            package
                .dependencies
                .iter()
                .filter(|dependency| FORBIDDEN_IN_INNER.contains(&dependency.as_str()))
                .map(move |dependency| format!("{} -> {dependency}", package.name))
        })
        .collect()
}

/// Every `.rs` file under a folder.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.file_name().is_some_and(|name| name != "target") {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// Lines of a source file outside its top-level `#[cfg(test)]` items: each such item is skipped
/// to its closing brace (or its `;`), and code after it counts again.
fn production_lines(text: &str) -> usize {
    let mut count = 0;
    let mut skipping = false;
    let mut depth: i64 = 0;
    let mut opened = false;
    for line in text.lines() {
        if !skipping && line.starts_with("#[cfg(test)]") {
            (skipping, depth, opened) = (true, 0, false);
            continue;
        }
        if !skipping {
            count += 1;
            continue;
        }
        for character in line.chars() {
            match character {
                '{' => (depth, opened) = (depth + 1, true),
                '}' => depth -= 1,
                _ => {}
            }
        }
        if (opened && depth <= 0) || (!opened && line.trim_end().ends_with(';')) {
            skipping = false;
        }
    }
    count
}

/// Inner-layer source lines that name an outer crate or a technology.
fn outer_mentions(file: &str, text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| OUTER_CRATE_PATHS.iter().any(|path| line.contains(path)))
        .map(|(number, _)| format!("{file}:{}", number + 1))
        .collect()
}

/// Source lines that open an `unsafe` block or function.
fn unsafe_uses(file: &str, text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            line.contains("unsafe {") || line.contains("unsafe fn") || line.contains("unsafe impl")
        })
        .map(|(number, _)| format!("{file}:{}", number + 1))
        .collect()
}

#[test]
fn every_package_has_a_layer_rule() {
    assert_eq!(undeclared(&workspace()), [] as [String; 0]);
}

#[test]
fn dependencies_only_point_inward() {
    assert_eq!(wrong_direction(&workspace()), [] as [String; 0]);
}

#[test]
fn inner_layers_declare_no_technology() {
    assert_eq!(technology_in_inner(&workspace()), [] as [String; 0]);
}

#[test]
fn inner_sources_never_name_outer_crates() {
    let mut found = Vec::new();
    for package in workspace()
        .iter()
        .filter(|package| INNER.contains(&package.name.as_str()))
    {
        for file in rust_files(&package.dir.join("src")) {
            let text = fs::read_to_string(&file).unwrap();
            found.extend(outer_mentions(&file.display().to_string(), &text));
        }
    }
    assert_eq!(found, [] as [String; 0]);
}

#[test]
fn unsafe_is_forbidden_everywhere() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("unsafe_code = \"forbid\""),
        "workspace must forbid unsafe code"
    );
    let mut found = Vec::new();
    for package in workspace() {
        let own = fs::read_to_string(package.dir.join("Cargo.toml")).unwrap();
        assert!(
            own.contains("[lints]\nworkspace = true"),
            "{} must inherit workspace lints",
            package.name
        );
        for file in rust_files(&package.dir.join("src")) {
            found.extend(unsafe_uses(
                &file.display().to_string(),
                &fs::read_to_string(&file).unwrap(),
            ));
        }
    }
    assert_eq!(found, [] as [String; 0]);
}

#[test]
fn production_files_stay_under_the_cap() {
    let mut oversize = Vec::new();
    for package in workspace() {
        for file in rust_files(&package.dir.join("src")) {
            let lines = production_lines(&fs::read_to_string(&file).unwrap());
            let name = file.display().to_string();
            let frozen = FROZEN_OVERSIZE.iter().any(|entry| name.ends_with(entry));
            if lines > FILE_CAP && !frozen {
                oversize.push(format!("{name}: {lines} lines"));
            }
        }
    }
    assert_eq!(oversize, [] as [String; 0]);
}

#[test]
fn production_code_after_a_test_helper_still_counts() {
    let text = "fn a() {}\n#[cfg(test)]\nmod helper {\n    fn h() {}\n}\nfn b() {\n}\n#[cfg(test)]\nmod tests;\nfn c() {}\n";
    assert_eq!(production_lines(text), 4);
    assert_eq!(
        production_lines("fn a() {}\n#[cfg(test)]\nmod tests {\n}\n"),
        1
    );
}

#[test]
fn detectors_catch_planted_violations() {
    let package = |name: &str, dependencies: &[&str]| Package {
        name: name.to_owned(),
        dir: PathBuf::new(),
        dependencies: dependencies
            .iter()
            .map(|dependency| (*dependency).to_owned())
            .collect(),
    };
    let planted = [
        package("rustymem-domain", &["rustymem-application", "rusqlite"]),
        package("rustymem-application", &["rustymem-domain"]),
        package("rogue", &[]),
    ];
    assert_eq!(
        wrong_direction(&planted),
        ["rustymem-domain -> rustymem-application"]
    );
    assert_eq!(
        technology_in_inner(&planted),
        ["rustymem-domain -> rusqlite"]
    );
    assert_eq!(undeclared(&planted), ["rogue"]);
    assert_eq!(
        outer_mentions("f.rs", "use rusqlite::Row;\n// rusqlite:: in a comment"),
        ["f.rs:1"]
    );
    assert_eq!(unsafe_uses("f.rs", "let x = 1;\nunsafe { x }"), ["f.rs:2"]);
    assert_eq!(production_lines("a\nb\n#[cfg(test)]\nc"), 2);
}
