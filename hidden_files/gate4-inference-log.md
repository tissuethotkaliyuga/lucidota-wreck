# Gate 4 inference log (design help only — never evidence, never submitted context)

Standing rule: >=2 lanes per material design question. Question: evidence
design for the LA-F09 submission (empty in-repo diff; fix lives in two
external files; finding state IMPLEMENTED). Prompt preserved in
gate4-inference-prompt.txt; raw returns in gate4-inference-cerebras.txt
and gate4-inference-groq.txt.

- Cerebras: candidate (1) — sha256sum of the two live external files +
  bash -n, expected after-hashes in the claim; (2) is the unrelated-test
  fallacy; (3) over-rejects an auditable out-of-repo change.
- Groq: candidate (1) — the evidence must invoke the artifacts the commit
  documents; (2) proves repo integrity, says nothing about the scripts;
  (3) would make deployed-infrastructure changes unmanageable.

Adjudication (mine, on the receipts): adopt (1), strengthened — the
evidence command itself asserts equality with the after-hashes documented
in commit 679909b (b0dc1a47... boot.sh, 6e251267... luci2ota-boot.sh), so
drift makes the run fail and the governor's EVIDENCE-01 gate rejects
rather than sealing a false pass. Live files were independently verified
to match both after-hashes and pass bash -n before submission. The claim
statement carries the finding's true state (IMPLEMENTED) — acceptance of
the transfer does not promote it.
