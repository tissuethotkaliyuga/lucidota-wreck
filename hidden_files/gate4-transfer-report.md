# Wreck Gate 4 — Transfer Report (Louisiana LA-F01–F10)

Executor: Gate 4 lane, 2026-12-02. Machinery: wreck-submit (wreck repo
commits 4f0226a + be16d25, branch pipe-wave/ci-repair), mode
maximum_throughput (wreck-mode.toml), CANON = CanonStore seed
(demo_canon), policy default-allow — identical policy binding to the
Gate 3 IG2 record. Receipts: ~/workspace/wreck/decisions/, hash-chained
from the IG2 seal; chain integrity verified end-to-end (every
parent_decision equals the previous record's seal; all Gate 4 receipts
verify under the Gate 4 key).

KEY DISCLOSURE: Gate 3's WRECK_SUBMIT_KEY was not recoverable from any
record available to this lane (candidate verification against the IG2
receipt failed for 14 candidate values; no assignment exists in the
wreck tree or Gate 3 commit messages). Gate 4 records are sealed under
a Gate 4 key generated for this segment, stored 0600 at
~/workspace/keys/wreck-submit/gate4.key (sha256 fingerprint
9246357bec5601f4…). The hash chain binds the segments; per-record
signature verification requires the segment's key.

## Per-submission verdicts (in chain order)

| # | change_id | base → head | verdict | evidence (executed by the bin at head) | wall |
|---|---|---|---|---|---|
| 1 | gate4-la-f02-f05 | bb99c39 → 8ca163a | ACCEPT, merged f30a967a | luci2ota-bin suite 11/0 | 508s |
| 2 | gate4-la-f03 | 8ca163a → 4c4cb3c | ACCEPT, merged | luci2ota-bin suite 12/0 | 430s |
| 3 | gate4-la-f04 | 4c4cb3c → 4538895 | ACCEPT, merged | luci2ota-bin suite 18/0 | 518s |
| 4 | gate4-la-f06 | 4538895 → 650c433 | ACCEPT, merged | F-06 python suite, exit 0; digest reproduces the manual 29/29 run byte-for-byte (2833453f40a9…) | 14s |
| 5 | gate4-la-f07 | 650c433 → 77f2bf5 | ACCEPT, merged | graphapp suite 105/0 with ONE named skip (see divergences) | 122s |
| 6 | gate4-la-f08 | 77f2bf5 → c0ab2a6 | ACCEPT, merged | graphapp suite 108/0 unfiltered | 138s |
| 7 | gate4-la-f09 | c0ab2a6 → 679909b | **REJECT (EVIDENCE-01: "empty scope: nothing to govern")**, sealed | external-file hash assertion + bash -n, exit 0, attached — the governor still rejects an empty declared scope | 7s |
| 8 | gate4-la-f10 | 679909b → f2592dd | ACCEPT, merged | check_provenance.py PASS under the manual path's no-repo condition | 9s |
| 9 | gate4-closure-item2-capindex | f2592dd → b3543ec | ACCEPT, merged | router-capindex suite 19/0 | 140s |
| 10 | gate4-closure-item4-mutants | b3543ec → 6e854a4 | ACCEPT, merged | luci2ota-bin suite 22/0 | 432s |
| 11 | gate4-closure-final-head | bb99c39 → 6e854a4 | **REJECT (EVIDENCE-01: claim C1 has no evidence)** — evidence run 497/2 in the clean-clone substrate | full workspace suite | 829s |
| 12 | gate4-closure-final-head-identical-inputs | bb99c39 → 6e854a4 | **REJECT (EVIDENCE-01)** — evidence 498/1 (receipts/ reconstructed; workflows/ still missing). Its first execution was killed by a runtime restart at ~9m51s with no record persisted (verified: chain head unchanged, report empty) and re-run identically | full workspace suite, receipts/ copied in | 507s (+~591s destroyed by the restart) |
| 13 | gate4-closure-final-head-identical-inputs-v3 | bb99c39 → 6e854a4 | **ACCEPT, merged** — evidence **499/0**, digest d856e24ceddf… | full workspace suite, BOTH sibling fixture dirs copied in | 589s |

## Differential proof (manual path vs Wreck path)

Manual path of record: CLOSURE-MATRIX.md + ESTABLISHMENT-RECEIPT.md
(final sweep at HEAD 6e854a4: build exit 0, tests 499/0, 73 targets).

Agreements (identical inputs → equivalent outputs):
- F-02+F-05 @8ca163a: 11/0 — the 3 f02/f05 regression tests inside the
  member run pass; manual finding-level evidence agrees.
- F-03 @4c4cb3c: 12/0 incl. the named F-03 regression test; manual:
  4 store::tests pass incl. the same test.
- F-04 @4538895: 18/0 = manual luci2ota-bin total at the F-sweep (18/0).
- F-06: evidence digest byte-identical to an independently re-executed
  29/29 run; manual 29/29 + 9/9 static. The LIVE gate failure (dense
  gate, two samples) is carried in the sealed claim verbatim; F-06
  remains INTEGRATED.
- F-08 @c0ab2a6: 108/0 = manual graphapp total (108/0).
- Item 2 @b3543ec: 19/0 incl. real_index 7/0 hermetic; manual at that
  head: workspace 495/0 with real_index 7/0.
- Item 4 @6e854a4: 22/0 (17 bin + 2 + 3); manual: bin unittests 17 at
  HEAD. Agrees.

Divergences (reported, never smoothed):
- D1 (F-07 evidence): member suite at 77f2bf5 is 105 passed / 1 failed
  unfiltered; the single failure is F-08's own acceptance test
  (f08_veil_conductance_matches_brute_oracle_on_nonzero_cut — reported
  0 vs oracle 0.0909…, the F-08 defect demonstrating itself one commit
  early; the shared test module landed with F-07's commit). F-07's
  evidence excludes exactly that test by name (--skip, visible in the
  sealed evidence command and its output); it runs green, unfiltered,
  in F-08's own submission. Classification: commit-sequencing artefact,
  fully named in the sealed claim.
- D2 (F-09): governed REJECTION, EVIDENCE-01 "empty scope: nothing to
  govern". The submission was executed exactly as briefed (documented
  claim, empty in-repo scope stated honestly; evidence = live external
  files byte-identical to the after-hashes in commit 679909b + bash -n,
  exit 0 and attached). The governor refuses to govern an empty scope.
  No scope was fabricated to force an accept. F-09 remains IMPLEMENTED
  in every record, including the closing claims.
- D3 (closing, attempts 1–2 → resolved at attempt 3): clean-clone
  substrate measured 497/2 vs manual 499/0. Diagnosed by re-execution
  in the attempts' own forks + source reading
  (crates/luci2ota-layer2/tests/migration.rs): the migration tests
  resolve CARGO_MANIFEST_DIR/../../.. to the repo's PARENT and read
  TWO untracked sibling directories — receipts/before-typed-dag/
  workflows/ (v1 originals; converter test, line 37) and workflows/
  (migrated v2 files; on-disk test, line 90). Attempt 2 reconstructed
  receipts/ only → 498/1 (exactly the second test). Attempt 3
  reconstructed both → **499/0, ACCEPTED**: under identical baseline
  inputs the Wreck path reproduces the manual path's closing result
  exactly. The hermeticity defect itself — workspace suite not green
  from a clean clone (497/499) — is a pre-existing finding of the
  Item-2 class, surfaced BY the transfer; reported, not repaired here
  (Gate 4 transfers; it does not modify Louisiana). Both rejection
  records stand sealed in the chain; nothing was smoothed.
- D4 (flake): http_auth's http_data_routes test failed once
  (ConnectionRefused) in a diagnostic re-run under heavy shared-box
  contention (496/3 in that re-run); it passed in the governor's own
  closing run and in three other luci2ota-bin runs today. Load flake,
  not a code state.

## Measured costs

| Path | Tokens | Latency / wall | CPU | Memory |
|---|---|---|---|---|
| Manual (Louisiana closure) | UNKNOWN (not instrumented) | final sweep build 61s + test 204s (2026-12-02T00:23–00:27Z, FINAL-SWEEP/SUMMARY.md); per-finding lane times not recorded | UNKNOWN | UNKNOWN |
| Wreck (Gate 4) | 2 inference calls (Cerebras + Groq, F-09 design; usage not reported by connectors → UNKNOWN) | 13 submissions, 4,832s total bin wall (per-submission walls in the table) + ~591s of closing-attempt-2 work destroyed by a runtime restart before its identical re-run | UNKNOWN (not instrumented; box shared with other programmes throughout) | UNKNOWN |

F-05's workload benchmarks (search p95 ratio 87.7× → 0.50×; ingest
31.0× → 1.80×) are capability measurements from the manual path,
reproduced in the closure matrix; the transfer does not re-measure
them (they are bound into F-02+F-05's sealed claim by reference to the
receipts).

## Staleness identification (Evidence Staleness Doctrine)

Method: queried the version bindings in the luci2ota-build receipts
against the two hardening commits — LC1 head-pinning (ledger-chain
7ec3c4d) and the H1/H2 pin hardening (ledger-integration 9e0e284).
Originals preserved untouched; verdicts below are present-validity
assessments, not edits.

STALE-UNDER-CURRENT-CONTRACT:
1. ledger-integration/RECEIPT.md §1 — "NEW defects 0 … the derivative
   verifies Clean under the Lane A verifier … signed head verifies
   against the recorded verifying key" (derivative tip seq 23,162, old
   key 6332e248…). (a) Its Clean is a ledger-chain prefix-era verdict
   (pre-4ba0f65 seq anchor, pre-7ec3c4d head-pinning): stale for any
   whole-chain reading (LC1). (b) Its derivative trust rests on
   verify_derivative under the anchor-embedded key (pre-9e0e284):
   stale under the pinned-key contract (H1/H2).
2. false-prophet/ledger-a3 REPORT.md §2 + suite verdict FAILURES=0
   (28/28), bound to ledger-integration @468c9f02 / ledger-chain
   @0b9e894: the A2-verifier agreement line ("ledger-verify-derivative
   exits 0, NEW DEFECTS TOTAL: 0") is a pre-hardening pass (H1/H2);
   the writer/anchor verdicts predate L2/L3 semantics (d4c64d9) and
   LC1. Valid for the frozen tree (their stated scope); stale as
   claims about current code.
3. The Dec 1 key-rotation derivative re-verification (23,175 records,
   new key f0d26a46…): executed pre-9e0e284 under anchor-embedded-key
   verification (H1 conditions) → stale; SUPERSEDED by the 9e0e284
   lane's pinned re-verification of the real derivative (0 defects
   under the real pin), which is the current-contract pass of record.
   The rotation artefacts (anchor, head sidecar) are preserved
   untouched.

Assessed and NOT stale: Lane A3's independent a3check fidelity proof
(own code, recorded key used as an external reference, tip bound —
satisfies the current contract's substance); the TUF test's tamper-only
catches (valid under both contracts — its (b)/(c) results were
disproofs of the old verifier, i.e. evidence FOR the hardening, not
passes); prosecution-1's LC5 closure (asserts discontinuity findings,
not a whole-chain Clean).

## Finding states after transfer (unchanged from the manual path)

CLOSED (7): F-02, F-03, F-04, F-05, F-07, F-08, F-10.
INTEGRATED (2): F-01 (commit identity of the audited tree permanently
UNKNOWN; byte-reproducibility UNKNOWN), F-06 (live dense gate FAILED
×2 samples; residual open).
IMPLEMENTED (1): F-09 (governed transfer rejected on empty scope;
state not promoted).

New evidenced finding (not a Louisiana finding; surfaced by Gate 4):
luci2ota-layer2 migration tests depend on an untracked sibling
fixtures directory (receipts/before-typed-dag/) outside the repo —
the workspace suite is not green from a clean clone (497/499).
Work order class: Item-2-style hermetic-fixture repair, in Louisiana's
own programme, not Gate 4's.

## DOOMSDAY activation receipt

gate4.json: DROPPED 2026-12-02 (all 13 submissions executed through
the bin; differential proof produced above, closing at 499/0 under
identical inputs). Decision records committed in the wreck repo as
7966ea1. wreck.json NOT dropped (Gate 5 independence proof has not
run). louisiana.json NOT dropped (7/10 CLOSED is not closure).

Source-tree note: the Louisiana repo working tree carries ONE
uncommitted modification not made by this transfer —
crates/luci2ota-layer2/src/ontology.rs, GO50_LOCK_SHA256 constant
changed (mtime 2026-12-02T02:02Z, before Gate 4 submissions ran).
All submissions bound to commit hashes; unaffected. Flagged for the
Louisiana programme.
