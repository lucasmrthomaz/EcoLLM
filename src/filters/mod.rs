pub mod ansi;
pub mod build_pkg;
pub mod fs_search;
pub mod generic;
pub mod git;
pub mod test_runner;

use crate::config::Profile;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Git,
    Test,
    BuildPkg,
    FsSearch,
    Generic,
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Category::Git => write!(f, "git"),
            Category::Test => write!(f, "test"),
            Category::BuildPkg => write!(f, "build"),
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

pub fn classify_command(command: &str) -> Category {
    let lower = command.trim().to_ascii_lowercase();
    let first_seg = lower
        .split([';', '|', '&'])
        .next()
        .unwrap_or(&lower)
        .trim();

    if first_seg.starts_with("git ") || first_seg == "git" {
        return Category::Git;
    }

    if first_seg.starts_with("cargo test")
        || first_seg.starts_with("pytest")
        || first_seg.starts_with("python -m pytest")
        || first_seg.starts_with("py -m pytest")
        || first_seg.starts_with("jest")
        || first_seg.starts_with("npx jest")
        || first_seg.starts_with("vitest")
        || first_seg.starts_with("npx vitest")
        || first_seg.starts_with("npm test")
        || first_seg.starts_with("npm run test")
        || first_seg.starts_with("pnpm test")
        || first_seg.starts_with("yarn test")
        || first_seg.starts_with("go test")
        || first_seg.starts_with("dotnet test")
    {
        return Category::Test;
    }

    if first_seg.starts_with("cargo build")
        || first_seg.starts_with("cargo check")
        || first_seg.starts_with("cargo clippy")
        || first_seg.starts_with("npm install")
        || first_seg.starts_with("npm ci")
        || first_seg.starts_with("npm run build")
        || first_seg.starts_with("pnpm install")
        || first_seg.starts_with("pnpm build")
        || first_seg.starts_with("yarn install")
        || first_seg.starts_with("yarn build")
        || first_seg.starts_with("bun install")
        || first_seg.starts_with("pip install")
        || first_seg.starts_with("uv pip install")
        || first_seg.starts_with("uv sync")
        || first_seg.starts_with("tsc")
        || first_seg.starts_with("npx tsc")
        || first_seg.starts_with("go build")
        || first_seg.starts_with("dotnet build")
    {
        return Category::BuildPkg;
    }

    if first_seg.starts_with("ls ")
        || first_seg == "ls"
        || first_seg.starts_with("dir ")
        || first_seg == "dir"
        || first_seg.starts_with("get-childitem")
        || first_seg.starts_with("gci ")
        || first_seg == "gci"
        || first_seg.starts_with("tree")
        || first_seg.starts_with("rg ")
        || first_seg.starts_with("grep ")
        || first_seg.starts_with("select-string")
        || first_seg.starts_with("find ")
    {
        return Category::FsSearch;
    }

    Category::Generic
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
        Category::BuildPkg => build_pkg::filter_build(&cleaned, exit_code, profile),
        Category::FsSearch => fs_search::filter_fs_search(command, &cleaned, profile),
        Category::Generic => generic::filter_generic(&cleaned, exit_code, profile),
    };

    // Always run generic dedup/head-tail safety cap if output is still huge
    let final_out = generic::ensure_budget(&filtered, exit_code, profile);
    let compressed = final_out.len() < raw.len();

    FilterResult {
        output: final_out,
        category,
        compressed,
    }
}
