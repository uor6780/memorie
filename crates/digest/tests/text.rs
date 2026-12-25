use digest::{condense, is_check, judge, redact};
use std::time::{Duration, Instant};

fn hidden(text: &str, secret: &str) {
    let clean = redact(text);
    assert!(!clean.contains(secret), "leaked {secret} in {clean}");
    assert!(clean.contains("[redacted]"), "{clean}");
    assert_eq!(redact(&clean), clean, "redacting twice changes the text");
}

#[test]
fn hides_credentials() {
    // Built in pieces so that secret scanners do not flag this file.
    let body = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8";
    for prefix in ["sk-", "sk-ant-api03-", "sk-proj-", "ghp_", "github_pat_", "glpat-", "npm_", "xoxb-", "hf_"] {
        let key = format!("{prefix}{body}");
        hidden(&format!("the key is {key} here"), &key);
    }
    let aws = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    hidden(&format!("aws_access_key_id = {aws}"), &aws);
    hidden(&format!("curl -H 'Authorization: Bearer {body}' https://example.com"), body);
    hidden("Authorization: Basic dXNlcjpwYXNzd29yZA==", "dXNlcjpwYXNzd29yZA");
    hidden("DATABASE_URL=postgres://app:s3cretpw@db.example.com:5432/app", "s3cretpw");
    hidden("API_KEY=abcdefghijk", "abcdefghijk");
    hidden("export STRIPE_SECRET='q8w7e6r5t4y3'", "q8w7e6r5t4y3");
    hidden("password: \"hunter2\"", "hunter2");
    hidden("{\"client_secret\": \"9f8e7d6c5b4a3210\"}", "9f8e7d6c5b4a3210");
    hidden("{\\\"token\\\": \\\"9f8e7d6c5b4a3210\\\"}", "9f8e7d6c5b4a3210");
    hidden("mysql --password hunter2xyz app", "hunter2xyz");
    hidden("curl -u admin:letmein9 https://example.com", "letmein9");
}

#[test]
fn hides_every_kind_of_provider_key() {
    let long = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a";
    let upper = "A1B2C3D4E5F6A7B8";
    for (prefix, rest) in [
        ("gho_", long), ("ghu_", long), ("ghs_", long), ("ghr_", long), ("xapp-", long),
        ("ASIA", upper), ("AIza", &long[..35]), ("ya29.", long), ("sk_live_", long),
        ("rk_test_", long), ("whsec_", long), ("npm_", &long[..36]), ("pypi-", long),
        ("gsk_", long), ("xai-", long), ("SG.a1b2c3d4e5f6a7b8c9.", long), ("dop_v1_", long),
        ("shpat_", &long[..32]), ("shpss_", &long[..32]), ("sbp_", &long[..40]),
        ("eyJhbGciOi1.eyJzdWIiOi1.", long),
    ] {
        let key = format!("{prefix}{rest}");
        hidden(&format!("value {key} end"), &key);
    }
    hidden("MY-SIGNING-KEY: 8f7e6d5c4b3a", "8f7e6d5c4b3a");
    hidden("AccessKey=8f7e6d5c4b3a", "8f7e6d5c4b3a");
    hidden("PASSPHRASE=8f7e6d5c4b3a", "8f7e6d5c4b3a");
}

#[test]
fn hides_private_key_blocks() {
    let line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7";
    let whole = format!("before\n-----BEGIN RSA PRIVATE KEY-----\n{line}\n{line}\n-----END RSA PRIVATE KEY-----\nafter");
    assert_eq!(redact(&whole), "before\n[redacted]\nafter");
    let cut = format!("-----BEGIN PRIVATE KEY-----\n{line}\n{line}");
    assert!(!redact(&cut).contains(line));
}

#[test]
fn leaves_ordinary_code_alone() {
    for code in [
        "const token = getToken(request);",
        "let secret = self.secret.clone();",
        "interface Login { password: string; token?: string }",
        "max_tokens: 4096, token_count = 123456789",
        "tokenizer: \"cl100k_base_v2\"",
        "if (password === confirmPassword) {",
        "<input type=\"password\" name=\"password\" />",
        "password: ${{ secrets.DB_PASSWORD }}",
        "DB_PASSWORD=$DB_PASSWORD",
        "const API_KEY = process.env.API_KEY;",
        ".sk-loading-indicator-wrapper-large { color: red }",
        "postgres://user:${PASSWORD}@localhost/app",
        "The password must have 8 characters; the token expires in 3600s.",
        "let private_key_path = \"keys/server1.pem\";",
        "if text.contains(\"-----BEGIN PRIVATE KEY-----\") { return true }",
        "http://localhost:3000/@user/app",
        "for token in tokens2.iter() {",
    ] {
        assert_eq!(redact(code), code);
    }
}

#[test]
fn redacts_a_megabyte_quickly() {
    let text = "let token = next_token(&mut stream); // password handling, see https://example.com/a?b=c\n".repeat(12_000);
    redact("warm up");
    let start = Instant::now();
    assert_eq!(redact(&text), text);
    let took = start.elapsed();
    println!("redact 1 MB: {took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn recognises_checks() {
    for cmd in [
        "cargo test", "cargo +nightly test -p store", "cargo clippy --all-targets", "cargo fmt --all -- --check",
        "cd crates/app && cargo check 2>&1 | tail -20", "npm test", "npm run test:unit -- --run", "npm run build",
        "pnpm --filter web test", "pnpm exec vitest run", "yarn jest src", "bun test", "npx tsc --noEmit",
        "npx --yes eslint .", "CI=1 pytest -q", "python -m pytest tests", "uv run pytest", "uv run ruff check .",
        "go test ./...", "make test", "make", "swift test", "xcodebuild test -scheme App", "./gradlew :app:test",
        "mvn -q verify", "dotnet test", "bundle exec rspec", "python manage.py test", "bash -lc 'cd web && npm test'",
        "./node_modules/.bin/vitest run", "node --test", "deno check main.ts", "turbo run lint", "mypy src",
        "git add . && cargo test",
    ] {
        assert!(is_check(cmd), "{cmd}");
    }
    for cmd in [
        "ls", "cat test.rs", "git commit -m 'run cargo test'", "echo cargo test", "grep -r pytest .", "npm install jest",
        "npm run dev", "cargo run", "cargo --version", "tsc --version", "git diff", "sed -n 1,20p Makefile",
        "rm -rf build", "cat <<EOF\ncargo test\nEOF", "make install", "", "'", "python script.py", "cargo fmt",
    ] {
        assert!(!is_check(cmd), "{cmd}");
    }
}

fn cargo_output(passing: usize) -> String {
    let mut out = String::from("\x1b[1m\x1b[32m   Compiling\x1b[0m app v0.1.0 (/work/app)\n    Finished `test` profile [unoptimized + debuginfo] target(s) in 3.20s\n     Running unittests src/lib.rs (target/debug/deps/app-1a2b)\n\nrunning 301 tests\n");
    for n in 0..passing {
        out += &format!("test parser::tests::handles_error_case_{n} ... ok\n");
    }
    out += "test parser::tests::keeps_order ... FAILED\n\nfailures:\n\n---- parser::tests::keeps_order stdout ----\n\nthread 'parser::tests::keeps_order' (4242) panicked at src/parser.rs:88:9:\nassertion `left == right` failed\n  left: 3\n right: 4\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n\nfailures:\n    parser::tests::keeps_order\n\ntest result: FAILED. 300 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.42s\n\nerror: test failed, to rerun pass `--lib`\n";
    out
}

#[test]
fn condenses_passing_lines_and_keeps_the_failure() {
    let out = cargo_output(300);
    let short = condense("cargo test", &out, 3_000).expect("worth condensing");
    assert!(short.len() * 5 < out.len(), "{} of {}", short.len(), out.len());
    for kept in ["src/parser.rs:88:9", "assertion `left == right` failed", "left: 3", "right: 4", "keeps_order ... FAILED",
        "test result: FAILED. 300 passed; 1 failed", "error: test failed", "[300 lines omitted]"] {
        assert!(short.contains(kept), "missing {kept} in\n{short}");
    }
    assert!(!short.contains('\x1b'));
}

#[test]
fn never_drops_a_failure_to_fit() {
    let mut out = cargo_output(600);
    for n in 0..40 {
        out += &format!("src/m{n}.ts({n},5): error TS2304: Cannot find name 'thing{n}'.\n");
    }
    let short = condense("cargo test && npx tsc", &out, 500).expect("worth condensing");
    for n in 0..40 {
        assert!(short.contains(&format!("src/m{n}.ts({n},5): error TS2304")));
    }
    let all_errors: String = (0..200)
        .map(|n| format!("src/m{n}.ts({n},5): error TS2304: Cannot find name 'thing{n}'.\n"))
        .collect();
    assert_eq!(condense("npx tsc", &all_errors, 500), None);
}

#[test]
fn narrows_long_logs_and_counts_repeats() {
    let mut out = String::new();
    for n in 0..300 {
        out += &format!("stage {n} of the bundle was written to the output folder\n");
    }
    out += "src/main.ts:4:2: error: boom\n";
    out += &"waiting for the lock file to be released\n".repeat(80);
    out += "done with problems";
    let short = condense("npm run build", &out, 2_000).unwrap();
    assert!(short.contains("src/main.ts:4:2: error: boom"));
    assert!(short.contains("[same line 79 more times]"), "{short}");
    assert!(short.ends_with("done with problems"));
}

#[test]
fn leaves_content_and_short_output_alone() {
    let long = cargo_output(300);
    for cmd in ["cat log.txt", "git diff", "grep -rn error src", "sed -n 1,400p a.rs", "cargo test | grep ok", "cat a.log && cargo test",
        "python script.py", "cargo run", "git log && cargo test", "curl example.com"] {
        assert_eq!(condense(cmd, &long, 1_000), None, "{cmd}");
    }
    assert_eq!(condense("cargo test", &cargo_output(3), 100), None);
    assert_eq!(condense("cargo test", &long, 1_000_000), None);
}

#[test]
fn proves_failure_from_output_only() {
    for out in [
        cargo_output(2).as_str(),
        "make: *** [Makefile:3: test] Error 1",
        "Tests:       1 failed, 3 passed, 4 total",
        "FAIL\texample.com/app/store\t0.012s",
        "=================== 1 failed, 4 passed in 0.12s ===================",
        "src/a.ts(3,1): error TS2322: Type 'string' is not assignable to type 'number'.",
        "✖ 3 problems (2 errors, 1 warning)",
    ] {
        assert!(judge("cargo test", out, None).ok == Some(false), "{out}");
    }
    for out in ["", "test result: ok. 5 passed; 0 failed; 0 ignored", "Tests: 4 passed, 4 total", "0 errors, 0 failed",
        "✖ 1 problem (0 errors, 1 warning)", "Found 0 errors", "test error_is_failed ... ok"] {
        assert!(judge("cargo test", out, None).ok != Some(false), "{out}");
    }
}

#[test]
fn hides_short_names_flags_and_url_tokens() {
    for (text, secret) in [
        ("DB_PASS=hunter2hunter2", "hunter2"),
        ("+STRIPE_KEY=abc123def456ghi789", "abc123"),
        ("SESSION_SALT=zzTop99887766", "zzTop"),
        ("sshpass -p s3cretpw ssh host", "s3cretpw"),
        ("mysql -u root -ps3cretpw db", "s3cretpw"),
        ("https://9f8e7d6c5b4a39281706f5e4d3c2b1a0@example.com/x", "9f8e7d"),
        ("https://hooks.slack.com/services/T0001/B0001/abcdEFGH1234abcdEFGH1234", "abcdEFGH"),
    ] {
        hidden(text, secret);
    }
    for text in [
        "151 passed; bypass=never1",
        "const SORT_KEY: &str = x;",
        "sort_key = \"created_at\"",
        "mysql -port 3306",
        "# pass 12\n# fail 0",
    ] {
        assert_eq!(redact(text), text);
    }
}
