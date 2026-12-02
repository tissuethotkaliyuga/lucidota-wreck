//! wreck-submit CLI: thin argument shell over wreck_submit::submit_with_port.
//!
//! Usage:
//!   wreck-submit --repo <path> --base <rev> --head <rev> --claim <claim.json>
//!                --workdir <dir> --receipts-dir <dir>
//!                [--canon <canon.json>] [--mode-file <path>] [--actor <name>]
//!
//! The governor key comes from the WRECK_SUBMIT_KEY environment
//! variable (fail closed when unset — a submission tool does not ship
//! a default signing key). The mode file resolves as: --mode-file,
//! else $WRECK_MODE_FILE, else ./wreck-mode.toml.
//!
//! Exit codes: 0 merged · 10 governed rejection · 11 blocked ·
//! 12 mode-disabled (decision computed, merge not executed) · 2 error.
//! The full report is printed as JSON on stdout.

use std::path::PathBuf;
use std::process::ExitCode;

use wreck_submit::{load_mode, now_iso, port_for, submit_with_port, ClaimSpec, Mode, SubmitRequest};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let need = |name: &str| -> Result<String, String> {
        arg(&args, name).ok_or_else(|| format!("missing required {}", name))
    };
    let run = || -> Result<(wreck_submit::SubmitReport, Mode), String> {
        let repo = PathBuf::from(need("--repo")?);
        let claim_path = PathBuf::from(need("--claim")?);
        let claim_text = std::fs::read_to_string(&claim_path)
            .map_err(|e| format!("cannot read claim {}: {}", claim_path.display(), e))?;
        let claim: ClaimSpec = serde_json::from_str(&claim_text)
            .map_err(|e| format!("claim {} is not a valid ClaimSpec: {}", claim_path.display(), e))?;
        let workdir = PathBuf::from(need("--workdir")?);
        let mode_path = arg(&args, "--mode-file")
            .or_else(|| std::env::var("WRECK_MODE_FILE").ok())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("wreck-mode.toml"));
        let (mode, mode_note) = load_mode(&mode_path)?;
        eprintln!("wreck-submit: {}", mode_note);
        let key = std::env::var("WRECK_SUBMIT_KEY")
            .map_err(|_| "WRECK_SUBMIT_KEY is not set — refusing to run without a governor key")?
            .into_bytes();
        let req = SubmitRequest {
            repo,
            base_rev: need("--base")?,
            head_rev: need("--head")?,
            claim,
            workdir: workdir.clone(),
            receipts_dir: PathBuf::from(need("--receipts-dir")?),
            canon_json: arg(&args, "--canon").map(PathBuf::from),
            mode,
            key,
            actor: arg(&args, "--actor").unwrap_or_else(|| "wreck-submit".to_string()),
            ts: now_iso(),
        };
        let change_id = req.claim.change_id.clone();
        let port = port_for(&workdir, &change_id);
        let report = submit_with_port(&req, &port)?;
        Ok((report, mode))
    };
    match run() {
        Ok((report, _mode)) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            if report.merged {
                ExitCode::from(0)
            } else if report.would_accept {
                ExitCode::from(12)
            } else if report.verdict.starts_with("blocked") {
                ExitCode::from(11)
            } else {
                ExitCode::from(10)
            }
        }
        Err(e) => {
            eprintln!("wreck-submit: error: {}", e);
            ExitCode::from(2)
        }
    }
}
