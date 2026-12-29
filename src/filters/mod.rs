pub mod ansi;
pub mod build_pkg;
pub mod devops;
pub mod fs_search;
pub mod generic;
pub mod git;
pub mod lint;
pub mod test_runner;

#[cfg(test)]
mod benchmarks;

use crate::config::Profile;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Git,
    Test,
    Lint,
    BuildPkg,
    DevOps,
    FsSearch,
    Generic,
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Category::Git => write!(f, "git"),
            Category::Test => write!(f, "test"),
            Category::Lint => write!(f, "lint"),
            Category::BuildPkg => write!(f, "build"),
            Category::DevOps => write!(f, "devops"),
            Category::FsSearch => write!(f, "fs"),
            Category::Generic => write!(f, "generic"),
        }
    }
}

pub struct FilterResult {
    pub output: String,
    pub category: Category,
    pub compressed: bool,
}

fn strip_leading_env_and_wrapper(seg: &str) -> &str {
    let mut s = seg.trim();
    loop {
        if let Some(rest) = s.strip_prefix("& ") {
            s = rest.trim_start();
            continue;
        }
        // Quote-aware POSIX inline env assignment: `KEY='val with spaces' cmd` or `KEY=val cmd`
        let bytes = s.as_bytes();
        let mut eq_idx = None;
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'=' {
                eq_idx = Some(i);
                break;
            }
            if b.is_ascii_whitespace() || b == b'-' && i == 0 || b == b'$' && i == 0 {
                break;
            }
        }
        if let Some(eq) = eq_idx {
            let mut i = eq + 1;
            let mut in_quote: Option<u8> = None;
            while i < bytes.len() {
                let b = bytes[i];
                if let Some(q) = in_quote {
                    if b == q {
                        in_quote = None;
                    }
                } else if b == b'\'' || b == b'"' {
                    in_quote = Some(b);
                } else if b.is_ascii_whitespace() {
                    break;
                }
                i += 1;
            }
            let rest = s[i..].trim_start();
            if !rest.is_empty() {
                s = rest;
                continue;
            }
        }
        break;
    }
    s
}

fn is_setup_segment(seg: &str) -> bool {
    seg.is_empty()
        || seg.starts_with("cd ")
        || seg == "cd"
        || seg.starts_with("set-location ")
        || seg.starts_with("push-location ")
        || seg.starts_with("pop-location")
        || seg.starts_with("$env:")
        || seg.starts_with("export ")
        || seg.starts_with("set ")
}

fn classify_segment(seg: &str) -> Category {
    let s = strip_leading_env_and_wrapper(seg);

    if s.starts_with("git ") || s == "git" {
        return Category::Git;
    }

    if s.starts_with("cargo test")
        || s.starts_with("pytest")
        || s.starts_with("python -m pytest")
        || s.starts_with("py -m pytest")
        || s.starts_with("jest")
        || s.starts_with("npx jest")
        || s.starts_with("vitest")
        || s.starts_with("npx vitest")
        || s.starts_with("npm test")
        || s.starts_with("npm run test")
        || s.starts_with("pnpm test")
        || s.starts_with("yarn test")
        || s.starts_with("go test")
        || s.starts_with("dotnet test")
    {
        return Category::Test;
    }

    if s.starts_with("cargo clippy")
        || s.starts_with("eslint")
        || s.starts_with("npx eslint")
        || s.starts_with("ruff")
        || s.starts_with("mypy")
        || s.starts_with("flake8")
        || s.starts_with("biome")
        || s.starts_with("npx biome")
        || s.starts_with("prettier")
        || s.starts_with("npx prettier")
        || s.starts_with("npm run lint")
        || s.starts_with("pnpm lint")
        || s.starts_with("yarn lint")
    {
        return Category::Lint;
    }

    if s.starts_with("cargo build")
        || s.starts_with("cargo check")
        || s.starts_with("cargo doc")
        || s.starts_with("npm install")
        || s.starts_with("npm ci")
        || s.starts_with("npm run build")
        || s.starts_with("npm audit")
        || s.starts_with("pnpm install")
        || s.starts_with("pnpm build")
        || s.starts_with("pnpm audit")
        || s.starts_with("yarn install")
        || s.starts_with("yarn build")
        || s.starts_with("bun install")
        || s.starts_with("pip install")
        || s.starts_with("uv pip install")
        || s.starts_with("uv sync")
        || s.starts_with("tsc")
        || s.starts_with("npx tsc")
        || s.starts_with("go build")
        || s.starts_with("dotnet build")
        || s.starts_with("mvn ")
        || s.starts_with("gradle ")
        || s.starts_with("./gradlew ")
        || s.starts_with("gradlew ")
    {
        return Category::BuildPkg;
    }

    if s.starts_with("gh ")
        || s.starts_with("docker ")
        || s.starts_with("docker-compose ")
        || s.starts_with("kubectl ")
        || s.starts_with("helm ")
        || s.starts_with("terraform ")
    {
        return Category::DevOps;
    }

    if s.starts_with("ls ")
        || s == "ls"
        || s.starts_with("dir ")
        || s == "dir"
        || s.starts_with("get-childitem")
        || s.starts_with("gci ")
        || s == "gci"
        || s.starts_with("tree")
        || s.starts_with("rg ")
        || s.starts_with("grep ")
        || s.starts_with("select-string")
        || s.starts_with("sls ")
        || s.starts_with("find ")
    {
        return Category::FsSearch;
    }

    Category::Generic
}

fn category_priority(cat: Category) -> u8 {
    match cat {
        Category::Test => 6,
        Category::Lint => 5,
        Category::Git => 4,
        Category::BuildPkg => 3,
        Category::DevOps => 2,
        Category::FsSearch => 1,
        Category::Generic => 0,
    }
}

/// Multi-segment command classifier: inspects all `;`, `&&`, `||`, `|` segments,
/// skips leading setup prefixes (`cd`, `Set-Location`, `$env:...=`, `export`),
/// and picks the highest-specificity payload category.
pub fn classify_command(command: &str) -> Category {
    let lower = command.trim().to_ascii_lowercase();
    let mut best = Category::Generic;

    for raw_seg in lower.split([';', '|', '&']) {
        let seg = raw_seg.trim();
        if is_setup_segment(seg) {
            continue;
        }
        let cat = classify_segment(seg);
        if category_priority(cat) > category_priority(best) {
            best = cat;
        }
    }

    best
}

pub fn apply_filters(command: &str, raw: &str, exit_code: i32, profile: Profile) -> FilterResult {
    let category = classify_command(command);
    if profile == Profile::Passthrough {
        return FilterResult {
            output: raw.to_string(),
            category,
            compressed: false,
        };
    }

    let cleaned = ansi::clean_terminal_noise(raw);
    let filtered = match category {
        Category::Git => git::filter_git(command, &cleaned, exit_code, profile),
        Category::Test => test_runner::filter_test(&cleaned, exit_code, profile),
        Category::Lint => lint::filter_lint(&cleaned, exit_code, profile),
        Category::BuildPkg => build_pkg::filter_build(&cleaned, exit_code, profile),
        Category::DevOps => devops::filter_devops(&cleaned, exit_code, profile),
        Category::FsSearch => fs_search::filter_fs_search(command, &cleaned, profile),
        Category::Generic => generic::filter_generic(&cleaned, exit_code, profile),
    };

    let final_out = generic::ensure_budget(&filtered, exit_code, profile);
    let compressed = final_out.len() < raw.len();

    FilterResult {
        output: final_out,
        category,
        compressed,
    }
}
