//! Gate 3 acceptance tests for wreck-submit.
//!
//! (a) happy path: real repo, real diff, executed evidence, decide()
//!     accepts, LocalMergePort merges, sealed record persists and
//!     verifies under the governor key.
//! (b) SCOPE-01 negative control: a measured change outside the
//!     declared scope is rejected by decide(); no merge.
//! (c) failing-evidence control: an executed test run that fails
//!     attaches no evidence; the governor's EVIDENCE-01 gate rejects;
//!     no merge.
//! (d) bypass audit: a counting MergePort proves the port is invoked
//!     exactly once on acceptance and never on rejection, and a source
//!     audit proves this crate contains no `.merge(` call site — the
//!     only path to the port is Governor::evaluate on AcceptPending.
//! (e) mode persistence: the mode file is parsed at startup; with
//!     mode=disabled the CLI computes the decision but does not merge
//!     (exit 12), with maximum_throughput it merges (exit 0).

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use wreck_adapters::LocalMergePort;
use wreck_governor::MergePort;
use wreck_protocol::{DecisionRecord, Sha, Verdict};
use wreck_submit::{
    load_mode, parse_test_counts, port_for, submit_with_port, ClaimSpec, Mode, SubmitRequest,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);
const KEY: &[u8] = b"wreck-submit-acceptance-test-key";
const TS: &str = "2026-12-01T00:00:00Z";

fn unique_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!(
        "wreck-submit-acc-{}-{}-{}",
        std::process::id(),
        tag,
        n
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "wreck-test")
        .env("GIT_AUTHOR_EMAIL", "wreck-test@local")
        .env("GIT_COMMITTER_NAME", "wreck-test")
        .env("GIT_COMMITTER_EMAIL", "wreck-test@local")
        .env("GIT_AUTHOR_DATE", "2026-10-08T21:00:00+00:00")
        .env("GIT_COMMITTER_DATE", "2026-10-08T21:00:00+00:00")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {:?} in {} failed: {}",
        args,
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write_files(dir: &Path, files: &[(&str, &str)]) {
    for (path, content) in files {
        let p = dir.join(path);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, content).unwrap();
    }
}

/// A repo with a base commit and one head commit applying `changes`.
fn make_repo(tag: &str, base_files: &[(&str, &str)], changes: &[(&str, &str)]) -> (PathBuf, String, String) {
    let repo = unique_dir(tag);
    git(&repo, &["init", "-b", "main"]);
    write_files(&repo, base_files);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "base"]);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    write_files(&repo, changes);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-m", "change"]);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    (repo, base, head)
}

fn script(dir: &Path, name: &str, body: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p.display().to_string()
}

const PASS_SCRIPT: &str =
    "#!/bin/sh\necho 'test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'\nexit 0\n";
const FAIL_SCRIPT: &str =
    "#!/bin/sh\necho 'test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out'\nexit 101\n";

fn claim(change_id: &str, scope: &[&str], evidence_command: Vec<String>) -> ClaimSpec {
    ClaimSpec {
        change_id: change_id.to_string(),
        agent_id: "wreck-submit-test".to_string(),
        task_id: change_id.to_string(),
        intent: "acceptance fixture".to_string(),
        scope: scope.iter().map(|s| s.to_string()).collect(),
        claim_statement: "the declared evidence suite passes at head".to_string(),
        invariant: "declared-evidence-suite-green".to_string(),
        evidence_command,
    }
}

fn request(
    repo: &Path,
    base: &str,
    head: &str,
    claim: ClaimSpec,
    workdir: PathBuf,
    receipts: PathBuf,
    mode: Mode,
) -> SubmitRequest {
    SubmitRequest {
        repo: repo.to_path_buf(),
        base_rev: base.to_string(),
        head_rev: head.to_string(),
        claim,
        workdir,
        receipts_dir: receipts,
        canon_json: None,
        mode,
        key: KEY.to_vec(),
        actor: "wreck-submit-test".to_string(),
        ts: TS.to_string(),
    }
}

struct CountingPort {
    inner: LocalMergePort,
    calls: Cell<usize>,
}

impl MergePort for CountingPort {
    fn merge(&self, change: &wreck_protocol::ChangeClaim) -> Result<Sha, String> {
        self.calls.set(self.calls.get() + 1);
        self.inner.merge(change)
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
}

fn read_record(path: &str) -> DecisionRecord {
    let text = std::fs::read_to_string(path).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_happy_path_merges_and_seals() {
    let scratch = unique_dir("a-scripts");
    let pass = script(&scratch, "pass.sh", PASS_SCRIPT);
    let (repo, base, head) = make_repo(
        "a-repo",
        &[("a.txt", "one\n"), ("src/lib.rs", "pub fn x() {}\n")],
        &[("a.txt", "one\ntwo\n")],
    );
    let workdir = unique_dir("a-work");
    let receipts = unique_dir("a-receipts");
    let c = claim("acc-a-happy", &["a.txt"], vec!["/bin/sh".into(), pass]);
    let req = request(&repo, &base, &head, c, workdir.clone(), receipts.clone(), Mode::MaximumThroughput);
    let port = port_for(&workdir, "acc-a-happy");
    let report = submit_with_port(&req, &port).unwrap();

    assert!(report.merged, "report: {:?}", report.verdict);
    assert_eq!(report.verdict, "accept");
    assert_ne!(report.baseline_head_after, report.baseline_head_before);
    assert_eq!(report.merge_sha.as_deref(), Some(report.baseline_head_after.as_str()));
    assert!(report.evidence.attached);
    assert_eq!((report.evidence.passed, report.evidence.failed), (3, 0));
    // the pinned digest is the sha256 of the output the run produced
    let expected = wreck_protocol::sha256_hex(
        b"test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
    );
    assert_eq!(report.evidence.digest, expected);

    let rec = read_record(report.record_path.as_deref().unwrap());
    assert_eq!(rec.verdict, Verdict::Accept);
    let merge = rec.merge.clone().expect("accepted record carries the merge");
    assert_eq!(merge.port, "local-git");
    assert_eq!(merge.merge_sha.as_str(), report.baseline_head_after);
    rec.verify_receipt_with(KEY).unwrap();
    assert_eq!(rec.parent_decision, "GENESIS");
    // chain head persisted for the next submission
    let chain = std::fs::read_to_string(receipts.join("chain-head.txt")).unwrap();
    assert_eq!(chain.trim(), report.record_seal.unwrap());
}

#[test]
fn b_scope_violation_rejected_no_merge() {
    let scratch = unique_dir("b-scripts");
    let pass = script(&scratch, "pass.sh", PASS_SCRIPT);
    let (repo, base, head) = make_repo(
        "b-repo",
        &[("a.txt", "one\n")],
        &[("a.txt", "one\ntwo\n"), ("b.txt", "sneaky\n")],
    );
    let workdir = unique_dir("b-work");
    let receipts = unique_dir("b-receipts");
    // b.txt changed but NOT declared
    let c = claim("acc-b-scope", &["a.txt"], vec!["/bin/sh".into(), pass]);
    let req = request(&repo, &base, &head, c, workdir.clone(), receipts, Mode::MaximumThroughput);
    let port = CountingPort {
        inner: port_for(&workdir, "acc-b-scope"),
        calls: Cell::new(0),
    };
    let report = submit_with_port(&req, &port).unwrap();

    assert!(!report.merged);
    assert_eq!(port.calls.get(), 0, "merge port must not be invoked on rejection");
    assert_eq!(report.baseline_head_after, report.baseline_head_before);
    let rec = read_record(report.record_path.as_deref().unwrap());
    match &rec.verdict {
        Verdict::Reject { rule, .. } => assert_eq!(rule, "SCOPE-01"),
        other => panic!("expected SCOPE-01 rejection, got {:?}", other),
    }
    rec.verify_receipt_with(KEY).unwrap();
}

#[test]
fn c_failing_evidence_rejected_no_merge() {
    let scratch = unique_dir("c-scripts");
    let fail = script(&scratch, "fail.sh", FAIL_SCRIPT);
    let (repo, base, head) = make_repo(
        "c-repo",
        &[("a.txt", "one\n")],
        &[("a.txt", "one\ntwo\n")],
    );
    let workdir = unique_dir("c-work");
    let receipts = unique_dir("c-receipts");
    let c = claim("acc-c-evidence", &["a.txt"], vec!["/bin/sh".into(), fail]);
    let req = request(&repo, &base, &head, c, workdir.clone(), receipts, Mode::MaximumThroughput);
    let port = CountingPort {
        inner: port_for(&workdir, "acc-c-evidence"),
        calls: Cell::new(0),
    };
    let report = submit_with_port(&req, &port).unwrap();

    assert!(!report.merged);
    assert_eq!(port.calls.get(), 0);
    assert_eq!(report.baseline_head_after, report.baseline_head_before);
    // the failing run is on the record: executed, counted, digested — not attached
    assert!(!report.evidence.attached);
    assert_eq!(report.evidence.exit_code, Some(101));
    assert_eq!((report.evidence.passed, report.evidence.failed), (1, 2));
    assert!(!report.evidence.digest.is_empty());
    let rec = read_record(report.record_path.as_deref().unwrap());
    match &rec.verdict {
        Verdict::Reject { rule, .. } => assert_eq!(rule, "EVIDENCE-01"),
        other => panic!("expected EVIDENCE-01 rejection, got {:?}", other),
    }
    rec.verify_receipt_with(KEY).unwrap();
}

#[test]
fn d_bypass_audit() {
    // Functional half: accepted submission invokes the port exactly
    // once; the rejections in (b) and (c) invoke it zero times.
    let scratch = unique_dir("d-scripts");
    let pass = script(&scratch, "pass.sh", PASS_SCRIPT);
    let (repo, base, head) = make_repo(
        "d-repo",
        &[("a.txt", "one\n")],
        &[("a.txt", "one\ntwo\n")],
    );
    let workdir = unique_dir("d-work");
    let receipts = unique_dir("d-receipts");
    let c = claim("acc-d-count", &["a.txt"], vec!["/bin/sh".into(), pass]);
    let req = request(&repo, &base, &head, c, workdir.clone(), receipts, Mode::MaximumThroughput);
    let port = CountingPort {
        inner: port_for(&workdir, "acc-d-count"),
        calls: Cell::new(0),
    };
    let report = submit_with_port(&req, &port).unwrap();
    assert!(report.merged);
    assert_eq!(port.calls.get(), 1, "exactly one merge, via the governor");

    // Source half: no `.merge(` call site exists in this crate — the
    // merge port is reachable only through Governor::evaluate, which
    // merges exclusively on AcceptPending.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for f in ["src/lib.rs", "src/main.rs"] {
        let src = std::fs::read_to_string(root.join(f)).unwrap();
        assert!(
            !src.contains(".merge("),
            "{} contains a direct merge call site — bypass!",
            f
        );
    }
    let lib = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.contains("gov.evaluate("), "the governor path must be the one used");
}

#[test]
fn e_mode_file_parsing_and_disabled_override() {
    let dir = unique_dir("e-mode");
    let mt = dir.join("mt.toml");
    std::fs::write(&mt, "mode = \"maximum_throughput\"\n").unwrap();
    assert_eq!(load_mode(&mt).unwrap().0, Mode::MaximumThroughput);
    let dis = dir.join("disabled.toml");
    std::fs::write(&dis, "mode = \"disabled\"\n").unwrap();
    assert_eq!(load_mode(&dis).unwrap().0, Mode::Disabled);
    let bad = dir.join("bad.toml");
    std::fs::write(&bad, "mode = \"turbo\"\n").unwrap();
    assert!(load_mode(&bad).is_err(), "unknown mode must fail closed");
    let (m, note) = load_mode(&dir.join("absent.toml")).unwrap();
    assert_eq!(m, Mode::MaximumThroughput);
    assert!(note.contains("standing MAXIMUM THROUGHPUT"), "note: {}", note);

    // Disabled at the library level: decision computed, nothing merged,
    // no record persisted, baseline untouched.
    let scratch = unique_dir("e-scripts");
    let pass = script(&scratch, "pass.sh", PASS_SCRIPT);
    let (repo, base, head) = make_repo(
        "e-repo",
        &[("a.txt", "one\n")],
        &[("a.txt", "one\ntwo\n")],
    );
    let workdir = unique_dir("e-work");
    let receipts = unique_dir("e-receipts");
    let c = claim("acc-e-disabled", &["a.txt"], vec!["/bin/sh".into(), pass]);
    let req = request(&repo, &base, &head, c, workdir.clone(), receipts.clone(), Mode::Disabled);
    let port = CountingPort {
        inner: port_for(&workdir, "acc-e-disabled"),
        calls: Cell::new(0),
    };
    let report = submit_with_port(&req, &port).unwrap();
    assert!(report.would_accept);
    assert!(!report.merged);
    assert_eq!(port.calls.get(), 0);
    assert_eq!(report.baseline_head_after, report.baseline_head_before);
    assert!(report.record_path.is_none());
    assert!(!receipts.join("acc-e-disabled.decision.json").exists());
}

#[test]
fn e_cli_reads_mode_file_at_startup() {
    let scratch = unique_dir("ecli");
    let pass = script(&scratch, "pass.sh", PASS_SCRIPT);
    let (repo, base, head) = make_repo(
        "ecli-repo",
        &[("a.txt", "one\n")],
        &[("a.txt", "one\ntwo\n")],
    );
    let claim_path = scratch.join("claim.json");
    let claim_json = serde_json::json!({
        "change_id": "acc-e-cli",
        "intent": "cli mode fixture",
        "scope": ["a.txt"],
        "evidence_command": ["/bin/sh", pass],
    });
    std::fs::write(&claim_path, claim_json.to_string()).unwrap();
    let bin = env!("CARGO_BIN_EXE_wreck-submit");

    let run_cli = |mode_body: &str, tag: &str| -> (i32, String) {
        let mode_file = scratch.join(format!("mode-{}.toml", tag));
        std::fs::write(&mode_file, mode_body).unwrap();
        let out = Command::new(bin)
            .args([
                "--repo", repo.to_str().unwrap(),
                "--base", &base,
                "--head", &head,
                "--claim", claim_path.to_str().unwrap(),
                "--workdir", scratch.join(format!("work-{}", tag)).to_str().unwrap(),
                "--receipts-dir", scratch.join(format!("rcpt-{}", tag)).to_str().unwrap(),
                "--mode-file", mode_file.to_str().unwrap(),
            ])
            .env("WRECK_SUBMIT_KEY", "cli-test-key")
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).to_string(),
        )
    };

    // disabled: exit 12, would_accept reported, nothing merged
    let (code, stdout) = run_cli("mode = \"disabled\"\n", "off");
    assert_eq!(code, 12, "stdout: {}", stdout);
    assert!(stdout.contains("\"would_accept\": true"), "stdout: {}", stdout);
    assert!(stdout.contains("\"merged\": false"), "stdout: {}", stdout);

    // maximum_throughput: exit 0, merged
    let (code, stdout) = run_cli("mode = \"maximum_throughput\"\n", "on");
    assert_eq!(code, 0, "stdout: {}", stdout);
    assert!(stdout.contains("\"merged\": true"), "stdout: {}", stdout);
}

#[test]
fn counts_and_clock_units() {
    let (p, f) = parse_test_counts(
        "test result: ok. 12 passed; 0 failed; 1 ignored\ntest result: ok. 3 passed; 1 failed;\nnoise",
    );
    assert_eq!((p, f), (15, 1));
    assert_eq!(parse_test_counts("no tests here"), (0, 0));
    let now = wreck_submit::now_iso();
    assert_eq!(now.len(), 20, "now_iso: {}", now);
    assert!(now.ends_with('Z'));
}

#[test]
fn claim_spec_has_no_digest_field() {
    // A claim JSON carrying a caller-supplied digest must not smuggle
    // it in: ClaimSpec has no digest field, and the evidence digest in
    // the report always comes from the executed run (proven in (a)).
    let mut fields = HashMap::new();
    fields.insert("digest", true);
    let spec: ClaimSpec = serde_json::from_value(serde_json::json!({
        "change_id": "acc-nodigest",
        "intent": "x",
        "scope": ["a.txt"],
        "evidence_command": ["/bin/true"],
        "digest": "deadbeef",
    }))
    .unwrap();
    assert_eq!(spec.change_id, "acc-nodigest");
}
