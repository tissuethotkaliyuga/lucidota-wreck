//! wreck-submit: the operator intake for the Wreck governor.
//!
//! Pipeline (no hand-carried steps, no bypass):
//!   1. Build the ChangeView from REAL repo state via the LocalGit
//!      adapter (mechanical `git diff base..head` on a clone at head).
//!   2. EXECUTE the declared evidence command in that tree; the digest
//!      pinned into the claim is sha256 of the output this run actually
//!      produced. Caller-supplied digests do not exist in this API.
//!   3. Load CANON via CanonStore and derive the governor Policy.
//!   4. Governor::decide() (via Governor::evaluate for the merge path).
//!      A failed evidence run attaches NO evidence, so the governor's
//!      own EVIDENCE-01 gate rejects the claim and seals the rejection —
//!      a failed run is never dressed up as passing evidence.
//!   5. The merge port is invoked ONLY inside Governor::evaluate, which
//!      merges exclusively on an AcceptPending verdict. This crate never
//!      calls MergePort::merge itself (acceptance test (d) greps for it).
//!   6. The sealed DecisionRecord is persisted as the receipt, chained
//!      to the previous record's seal via `chain-head.txt`.
//!
//! Mode: `wreck-mode.toml` is read at startup. `maximum_throughput`
//! (the estate's standing policy; also the default when the file is
//! absent) runs the full pipeline including the merge. `disabled` is
//! the operator override: decide() still runs and rejections still
//! seal, but an AcceptPending is reported as would-accept and NOT
//! merged — the governor API cannot seal an unmerged accept, and this
//! crate does not fork protocol semantics to fake one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use wreck_adapters::{LocalGit, LocalMergePort};
use wreck_canon::CanonStore;
use wreck_governor::{DecideOutcome, Governor, MergePort};
use wreck_protocol::{
    ChangeClaim, Claim, ClaimKind, DecisionRecord, Evidence, EvidenceKind, ScopeItem, Sha, Verdict,
};

/// Operating mode, from the persisted mode file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    MaximumThroughput,
    Disabled,
}

impl Mode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Mode::MaximumThroughput => "maximum_throughput",
            Mode::Disabled => "disabled",
        }
    }
}

/// Load the mode file. Absent file = the standing MAXIMUM THROUGHPUT
/// policy (the note says so; nothing is silent). Unknown value = error:
/// a mode the operator did not intend must fail closed, not default.
pub fn load_mode(path: &Path) -> Result<(Mode, String), String> {
    if !path.exists() {
        return Ok((
            Mode::MaximumThroughput,
            format!(
                "mode file {} absent — standing MAXIMUM THROUGHPUT policy applies by default",
                path.display()
            ),
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("wreck-submit: cannot read mode file {}: {}", path.display(), e))?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("mode") {
            if let Some(v) = rest.trim().strip_prefix('=') {
                let v = v.trim().trim_matches('"');
                return match v {
                    "maximum_throughput" => Ok((
                        Mode::MaximumThroughput,
                        format!("mode file {}: maximum_throughput", path.display()),
                    )),
                    "disabled" => Ok((
                        Mode::Disabled,
                        format!("mode file {}: disabled", path.display()),
                    )),
                    other => Err(format!(
                        "wreck-submit: unknown mode {:?} in {} (want maximum_throughput|disabled)",
                        other,
                        path.display()
                    )),
                };
            }
        }
    }
    Err(format!(
        "wreck-submit: no `mode = ...` line in {}",
        path.display()
    ))
}

/// The claim half of a submission, as JSON on disk. The scope is the
/// declared file list; the evidence spec is the command the bin will
/// execute itself. There is deliberately NO digest field anywhere in
/// this struct: digests are computed from executed output, never input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimSpec {
    pub change_id: String,
    #[serde(default = "default_agent")]
    pub agent_id: String,
    #[serde(default)]
    pub task_id: String,
    pub intent: String,
    pub scope: Vec<String>,
    #[serde(default = "default_statement")]
    pub claim_statement: String,
    #[serde(default = "default_invariant")]
    pub invariant: String,
    pub evidence_command: Vec<String>,
}

fn default_agent() -> String {
    "wreck-submit".to_string()
}
fn default_statement() -> String {
    "the declared evidence suite passes at head".to_string()
}
fn default_invariant() -> String {
    "declared-evidence-suite-green".to_string()
}

/// What one evidence execution actually did. The digest is over the
/// run's own stdout bytes followed by its stderr bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceRun {
    pub command: Vec<String>,
    pub exit_code: Option<i32>,
    pub passed: u32,
    pub failed: u32,
    pub digest: String,
    /// true iff this run's output was attached to the claim as evidence
    /// (only successful runs are evidence; see module docs).
    pub attached: bool,
}

/// Parse cargo-style `test result:` lines, summing every suite line.
/// Returns (passed, failed). Non-test commands yield (0, 0).
pub fn parse_test_counts(text: &str) -> (u32, u32) {
    let (mut passed, mut failed) = (0u32, 0u32);
    for line in text.lines() {
        if !line.contains("test result:") {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        for i in 1..toks.len() {
            if toks[i].starts_with("passed") {
                if let Ok(n) = toks[i - 1].parse::<u32>() {
                    passed += n;
                }
            }
            if toks[i].starts_with("failed") {
                if let Ok(n) = toks[i - 1].parse::<u32>() {
                    failed += n;
                }
            }
        }
    }
    (passed, failed)
}

/// Execute the evidence command in `cwd` and pin what it produced.
pub fn run_evidence(command: &[String], cwd: &Path) -> Result<EvidenceRun, String> {
    if command.is_empty() {
        return Err("wreck-submit: evidence_command is empty".into());
    }
    let out = Command::new(&command[0])
        .args(&command[1..])
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("wreck-submit: evidence command failed to spawn: {}", e))?;
    let mut bytes = out.stdout.clone();
    bytes.extend_from_slice(&out.stderr);
    let text = String::from_utf8_lossy(&bytes);
    let (passed, failed) = parse_test_counts(&text);
    let success = out.status.success() && failed == 0;
    Ok(EvidenceRun {
        command: command.to_vec(),
        exit_code: out.status.code(),
        passed,
        failed,
        digest: wreck_protocol::sha256_hex(&bytes),
        attached: success,
    })
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "wreck")
        .env("GIT_AUTHOR_EMAIL", "wreck@local")
        .env("GIT_COMMITTER_NAME", "wreck")
        .env("GIT_COMMITTER_EMAIL", "wreck@local")
        .output()
        .map_err(|e| format!("wreck-submit: git failed to spawn: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "wreck-submit: git {:?} failed in {}: {}",
            args,
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn resolve_sha(repo: &Path, rev: &str) -> Result<Sha, String> {
    let full = git(repo, &["rev-parse", rev])?;
    Sha::new(&full)
}

/// The prepared substrate: a baseline clone checked out at base and a
/// fork clone (via the LocalGit adapter) checked out at head.
pub struct Substrate {
    pub baseline: PathBuf,
    pub fork: PathBuf,
}

pub fn prepare_substrate(
    repo: &Path,
    workdir: &Path,
    change_id: &str,
    base: &Sha,
    head: &Sha,
) -> Result<Substrate, String> {
    let lg = LocalGit::new(workdir);
    let baseline = lg.baseline_path();
    if baseline.exists() {
        return Err(format!(
            "wreck-submit: workdir {} already has a baseline — use a fresh workdir per submission",
            workdir.display()
        ));
    }
    std::fs::create_dir_all(workdir).map_err(|e| e.to_string())?;
    let out = Command::new("git")
        .args([
            "clone",
            "--quiet",
            repo.to_str().ok_or("wreck-submit: repo path not UTF-8")?,
            baseline.to_str().ok_or("wreck-submit: workdir not UTF-8")?,
        ])
        .output()
        .map_err(|e| format!("wreck-submit: clone failed to spawn: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "wreck-submit: clone of {} failed: {}",
            repo.display(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    git(&baseline, &["checkout", "--quiet", base.as_str()])?;
    let fork = lg.fork(change_id)?;
    git(&fork, &["checkout", "--quiet", head.as_str()])?;
    Ok(Substrate { baseline, fork })
}

/// The standard local-git merge port for a prepared substrate.
pub fn port_for(workdir: &Path, change_id: &str) -> LocalMergePort {
    let lg = LocalGit::new(workdir);
    let mut forks = HashMap::new();
    forks.insert(change_id.to_string(), lg.fork_path(change_id));
    LocalMergePort {
        baseline: lg.baseline_path(),
        forks,
    }
}

pub struct SubmitRequest {
    pub repo: PathBuf,
    pub base_rev: String,
    pub head_rev: String,
    pub claim: ClaimSpec,
    pub workdir: PathBuf,
    pub receipts_dir: PathBuf,
    /// CANON rules JSON (array of CanonRule). None = the CanonStore
    /// seed (`demo_canon`) — stated in the report either way.
    pub canon_json: Option<PathBuf>,
    pub mode: Mode,
    pub key: Vec<u8>,
    pub actor: String,
    pub ts: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubmitReport {
    pub change_id: String,
    pub mode: String,
    pub verdict: String,
    pub verdict_rule: Option<String>,
    pub merged: bool,
    pub merge_sha: Option<String>,
    pub would_accept: bool,
    pub record_path: Option<String>,
    pub record_seal: Option<String>,
    pub evidence: EvidenceRun,
    pub canon_source: String,
    pub baseline_head_before: String,
    pub baseline_head_after: String,
    pub view_files: Vec<String>,
}

fn persist_record(
    receipts_dir: &Path,
    rec: &DecisionRecord,
    key: &[u8],
) -> Result<(PathBuf, String), String> {
    rec.verify_receipt_with(key)?;
    std::fs::create_dir_all(receipts_dir).map_err(|e| e.to_string())?;
    let path = receipts_dir.join(format!("{}.decision.json", rec.change_id));
    let json = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    let seal = rec
        .receipt
        .get("seal")
        .and_then(|v| v.as_str())
        .ok_or("wreck-submit: sealed record missing seal")?
        .to_string();
    std::fs::write(receipts_dir.join("chain-head.txt"), format!("{}\n", seal))
        .map_err(|e| e.to_string())?;
    Ok((path, seal))
}

fn chain_head(receipts_dir: &Path) -> Option<String> {
    let p = receipts_dir.join("chain-head.txt");
    let s = std::fs::read_to_string(p).ok()?;
    let s = s.trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn verdict_strings(v: &Verdict) -> (String, Option<String>) {
    match v {
        Verdict::Accept => ("accept".to_string(), None),
        Verdict::Reject { reason, rule } => {
            (format!("reject: {}", reason), Some(rule.clone()))
        }
        Verdict::NeedsRebase { onto } => (format!("needs_rebase onto {}", onto), None),
        Verdict::Blocked { by } => (format!("blocked by {}", by.join(",")), None),
    }
}

/// Run one governed submission end to end. The merge port is a
/// parameter so tests can observe it; the only code path that can
/// reach it is Governor::evaluate on an accepted verdict.
pub fn submit_with_port(
    req: &SubmitRequest,
    port: &dyn MergePort,
) -> Result<SubmitReport, String> {
    let base = resolve_sha(&req.repo, &req.base_rev)?;
    let head = resolve_sha(&req.repo, &req.head_rev)?;
    let spec = &req.claim;
    ChangeClaim::validate_change_id(&spec.change_id)?;

    let sub = prepare_substrate(&req.repo, &req.workdir, &spec.change_id, &base, &head)?;
    let baseline_head_before = git(&sub.baseline, &["rev-parse", "HEAD"])?;

    // 1. Measured view from real repo state (adapter-built).
    let scope_items: Vec<ScopeItem> = spec
        .scope
        .iter()
        .map(|p| ScopeItem::File { path: p.clone() })
        .collect();
    let lg = LocalGit::new(&req.workdir);
    let mut view = lg.diff_view(&spec.change_id, &scope_items, &sub.fork, &base, &head)?;
    lg.measure_symbols(&sub.fork, &head, &mut view)?;
    let view_files: Vec<String> = view.files.iter().map(|f| f.path.clone()).collect();

    // 2. Evidence: executed here, at head, in the fork tree.
    let ev = run_evidence(&spec.evidence_command, &sub.fork)?;

    // Claim assembly. Only a successful run becomes evidence.
    let mut change = ChangeClaim::propose(
        &spec.change_id,
        &spec.agent_id,
        if spec.task_id.is_empty() {
            &spec.change_id
        } else {
            &spec.task_id
        },
        base.clone(),
        head.clone(),
        &spec.intent,
    )?;
    change.scope = scope_items;
    change.claims = vec![Claim {
        id: "C1".to_string(),
        statement: spec.claim_statement.clone(),
        kind: ClaimKind::PassesInvariant {
            invariant: spec.invariant.clone(),
        },
    }];
    if ev.attached {
        change.evidence = vec![Evidence {
            id: "E1".to_string(),
            kind: EvidenceKind::Test,
            reference: format!(
                "C1: executed `{}` at {}",
                spec.evidence_command.join(" "),
                head.as_str()
            ),
            digest: ev.digest.clone(),
        }];
    }

    // 3. CANON + policy via the existing CanonStore machinery.
    let (store, canon_source) = match &req.canon_json {
        Some(p) => {
            let text = std::fs::read_to_string(p)
                .map_err(|e| format!("wreck-submit: cannot read canon {}: {}", p.display(), e))?;
            (
                CanonStore::from_json(&text)?,
                format!("canon file {}", p.display()),
            )
        }
        None => (
            wreck_canon::demo_canon(),
            "CanonStore seed (demo_canon) — no --canon file given".to_string(),
        ),
    };
    let policy = store.to_policy();

    // Governor, chained to the last persisted seal when one exists.
    let mut gov = match chain_head(&req.receipts_dir) {
        Some(h) => Governor::with_head(policy, req.key.clone(), &req.actor, &h),
        None => Governor::new(policy, req.key.clone(), &req.actor),
    };

    let mut report = SubmitReport {
        change_id: spec.change_id.clone(),
        mode: req.mode.as_str().to_string(),
        verdict: String::new(),
        verdict_rule: None,
        merged: false,
        merge_sha: None,
        would_accept: false,
        record_path: None,
        record_seal: None,
        evidence: ev,
        canon_source,
        baseline_head_before: baseline_head_before.clone(),
        baseline_head_after: baseline_head_before,
        view_files,
    };

    match req.mode {
        Mode::Disabled => {
            // Operator override: decide only. The merge port is never
            // touched in this branch — there is no call site for it.
            match gov.decide(&mut change, &view, &[], &HashSet::new(), &req.ts)? {
                DecideOutcome::AcceptPending { .. } => {
                    report.verdict =
                        "accept (pending) — merge NOT executed: mode disabled".to_string();
                    report.would_accept = true;
                }
                DecideOutcome::Decided(rec) => {
                    let (v, rule) = verdict_strings(&rec.verdict);
                    report.verdict = v;
                    report.verdict_rule = rule;
                    let (path, seal) = persist_record(&req.receipts_dir, &rec, &req.key)?;
                    report.record_path = Some(path.display().to_string());
                    report.record_seal = Some(seal);
                }
            }
        }
        Mode::MaximumThroughput => {
            // evaluate() = decide -> (AcceptPending only) merge ->
            // complete_merge, with merge failures sealed as rejections.
            // It is the sole path from this crate to the merge port.
            let rec = gov.evaluate(&mut change, &view, &[], &HashSet::new(), port, &req.ts)?;
            let (v, rule) = verdict_strings(&rec.verdict);
            report.verdict = v;
            report.verdict_rule = rule;
            if let Some(m) = &rec.merge {
                report.merged = true;
                report.merge_sha = Some(m.merge_sha.as_str().to_string());
            }
            let (path, seal) = persist_record(&req.receipts_dir, &rec, &req.key)?;
            report.record_path = Some(path.display().to_string());
            report.record_seal = Some(seal);
        }
    }

    report.baseline_head_after = git(&sub.baseline, &["rev-parse", "HEAD"])?;
    Ok(report)
}

/// Current UTC time as ISO-8601 (seconds precision), no dependencies.
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
