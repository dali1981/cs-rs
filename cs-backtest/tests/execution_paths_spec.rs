use std::path::Path;

#[test]
fn execution_paths_doc_exists_and_has_required_sections() {
    let docs_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs");
    let execution_paths = docs_dir.join("execution_paths.md");

    assert!(
        execution_paths.exists(),
        "missing {}",
        execution_paths.display()
    );

    let text = std::fs::read_to_string(&execution_paths).expect("read execution_paths.md");
    let lower = text.to_lowercase();

    assert!(
        text.contains("cargo run -p cs-cli --bin cs -- backtest"),
        "expected canonical `cs backtest` command in execution_paths.md"
    );
    assert!(
        text.contains("CLI -> config -> use_case -> services -> domain -> adapters"),
        "expected canonical production path in execution_paths.md"
    );
    assert!(
        lower.contains("production"),
        "expected `production` classification"
    );
    assert!(
        lower.contains("test-support"),
        "expected `test-support` classification"
    );
    assert!(
        lower.contains("benchmark"),
        "expected `benchmark` classification"
    );
    assert!(
        lower.contains("experimental"),
        "expected `experimental` classification"
    );
    assert!(lower.contains("dead"), "expected `dead` classification");
    assert!(
        lower.contains("remove") || lower.contains("quarantine"),
        "expected dead/misleading proposed action (`remove` or `quarantine`)"
    );
}

const PATH_CHECKED_DOCS: [&str; 6] = [
    "docs/execution_paths.md",
    "docs/ARCHITECTURE_AND_RUN_SPEC.md",
    "docs/run_contract.md",
    "README.md",
    "configs/README.md",
    "docs/architecture/bounded-context-map.md",
];

/// Repo paths a markdown file points at: backticked spans in prose, and
/// `configs/...` words in fenced commands. Scanning stops at a historical section.
fn referenced_paths(text: &str) -> Vec<String> {
    let is_repo_path = |s: &str| {
        ["cs-", "configs/", "docs/", "fixtures/", "scripts/"]
            .iter()
            .any(|root| s.starts_with(root))
            && s.contains('/')
            && !s.contains(char::is_whitespace)
    };
    let mut found = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            found.extend(
                line.split_whitespace()
                    .filter(|w| w.starts_with("configs/"))
                    .map(str::to_string),
            );
        } else if line.starts_with("## Historical") {
            break;
        } else {
            for span in line.split('`').skip(1).step_by(2) {
                let path = span.split("::").next().unwrap_or(span);
                if is_repo_path(path) {
                    found.extend(expand_braces(path));
                }
            }
        }
    }
    found
}

/// `a/{b,c}` is `a/b` and `a/c` (one level).
fn expand_braces(path: &str) -> Vec<String> {
    match path
        .split_once('{')
        .and_then(|(head, rest)| rest.split_once('}').map(|(alts, tail)| (head, alts, tail)))
    {
        Some((head, alts, tail)) => alts
            .split(',')
            .map(|alt| format!("{head}{}{tail}", alt.trim()))
            .collect(),
        None => vec![path.to_string()],
    }
}

#[test]
fn documented_repo_paths_exist_on_disk() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut missing = Vec::new();
    for doc in PATH_CHECKED_DOCS {
        let text =
            std::fs::read_to_string(root.join(doc)).unwrap_or_else(|e| panic!("read {doc}: {e}"));
        let paths = referenced_paths(&text);
        assert!(!paths.is_empty(), "no repo path found in {doc}");
        for path in paths {
            let exists = match path.strip_suffix("/*") {
                Some(dir) => root.join(dir).is_dir(),
                None => root.join(&path).exists(),
            };
            if !exists {
                missing.push(format!("{doc}: {path}"));
            }
        }
    }
    assert!(missing.is_empty(), "missing paths:\n{}", missing.join("\n"));
}
