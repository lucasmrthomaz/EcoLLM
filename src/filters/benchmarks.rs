use crate::config::Profile;
use crate::filters::{apply_filters, classify_command, Category};
use crate::tokens::estimate_tokens;

#[test]
fn multi_segment_classifier_handles_compound_commands() {
    assert_eq!(classify_command("cd d:\\repo; cargo test --quiet"), Category::Test);
    assert_eq!(
        classify_command("Set-Location src; $env:RUST_LOG='debug'; git status --short"),
        Category::Git
    );
    assert_eq!(
        classify_command("RUSTFLAGS='-D warnings' cargo clippy --all-targets"),
        Category::Lint
    );
    assert_eq!(
        classify_command("cd infra && docker build . | tee build.log"),
        Category::DevOps
    );
    assert_eq!(
        classify_command("Get-ChildItem -Recurse | Select-Object Name"),
        Category::FsSearch
    );
}

#[test]
fn golden_benchmark_docker_devops_saves_tokens_and_preserves_signal() {
    let mut raw = String::new();
    for i in 0..35 {
        raw.push_str(&format!("sha256:layer{i:02}: Pulling fs layer\n"));
        raw.push_str(&format!("sha256:layer{i:02}: Waiting\n"));
        raw.push_str(&format!("sha256:layer{i:02}: Verifying Checksum\n"));
        raw.push_str(&format!("sha256:layer{i:02}: Download complete\n"));
        raw.push_str(&format!("sha256:layer{i:02}: Pull complete\n"));
    }
    raw.push_str("Successfully built 9f8e7d6c5b4a\n");
    raw.push_str("Successfully tagged ecollm:latest\n");

    let res = apply_filters("docker build .", &raw, 0, Profile::Balanced);
    assert_eq!(res.category, Category::DevOps);
    let raw_tok = estimate_tokens(&raw);
    let out_tok = estimate_tokens(&res.output);
    let saved_pct = ((raw_tok - out_tok) as f64 / raw_tok as f64) * 100.0;

    assert!(saved_pct >= 80.0, "expected >=80% savings, got {saved_pct:.1}%");
    assert!(res.output.contains("Successfully built 9f8e7d6c5b4a"));
    assert!(res.output.contains("Successfully tagged ecollm:latest"));
}

#[test]
fn golden_benchmark_lint_saves_boilerplate_and_preserves_all_errors() {
    let mut raw = String::new();
    for i in 0..25 {
        raw.push_str(&format!("   Compiling crate-{i} v0.1.0\n"));
    }
    raw.push_str(
        "warning: unused variable: `x` [unused_variables]\n\
          --> src/app.rs:12:9\n\
           |\n\
        12 |     let x = 42;\n\
           |         ^ help: if this is intentional, prefix it with an underscore: `_x`\n\
           |\n\
           = note: `#[warn(unused_variables)]` on by default\n\
           = help: for further information visit https://rust-lang.github.io/rust-clippy/\n\
        error[E0308]: mismatched types\n\
          --> src/app.rs:25:14\n\
           |\n\
        25 |     return \"bad\";\n\
           |            ^^^^^ expected `usize`, found `&str`\n",
    );

    let res = apply_filters("cargo clippy", &raw, 1, Profile::Balanced);
    assert_eq!(res.category, Category::Lint);
    let raw_tok = estimate_tokens(&raw);
    let out_tok = estimate_tokens(&res.output);
    let saved_pct = ((raw_tok - out_tok) as f64 / raw_tok as f64) * 100.0;

    assert!(saved_pct >= 45.0, "expected >=45% savings, got {saved_pct:.1}%");
    assert!(res.output.contains("error[E0308]: mismatched types"));
    assert!(res.output.contains("src/app.rs:25:14"));
    assert!(res.output.contains("warning: unused variable"));
}

#[test]
fn aggressive_profile_tighter_than_balanced_and_preserves_errors() {
    assert_eq!(classify_command("sls foo src/"), Category::FsSearch);
    assert_eq!(classify_command("cargo doc --no-deps"), Category::BuildPkg);
    assert_eq!(classify_command("mvn package"), Category::BuildPkg);

    let mut build_ok = String::new();
    for i in 0..30 {
        build_ok.push_str(&format!("Checking crate-{i} v0.1.0\n"));
        build_ok.push_str(&format!("Compiling crate-{i} v0.1.0\n"));
    }
    build_ok.push_str("Finished `dev` profile in 3.2s\n");

    let bal = apply_filters("cargo check", &build_ok, 0, Profile::Balanced);
    let agg = apply_filters("cargo check", &build_ok, 0, Profile::Aggressive);
    assert!(agg.output.len() < bal.output.len());
    assert!(agg.output.contains("Finished `dev` profile"));

    let mut build_err = String::from("Checking app v0.1.0\n");
    build_err.push_str("error[E0425]: cannot find value `missing` in this scope\n");
    build_err.push_str("  --> src/main.rs:10:5\n");
    let agg_err = apply_filters("cargo check", &build_err, 1, Profile::Aggressive);
    assert!(agg_err.output.contains("error[E0425]"));
    assert!(agg_err.output.contains("src/main.rs:10:5"));
}
