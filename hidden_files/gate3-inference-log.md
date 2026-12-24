# Gate 3 (wreck-submit) — inference consultation log, 2026-12-01

Standing order: ≥2 lanes per material design question; inference is drafting help only, never evidence. Prompt: hidden_files/gate3-inference-prompt.txt. Raw outputs: gate3-inference-{cerebras,groq,nim}.txt in this directory.

## Lanes
- Cerebras (qwen/gpt-oss via connector): responded; output leaked chain-of-thought (known connector behaviour), token budget cut it mid-Q2. Q1 verdict recoverable from its reasoning: A. Q2: leaned B, no clean final. Q3: not reached.
- Groq: clean response. Q1=A, Q2=A, Q3=no objection to new workspace member crate (lib+bin+integration tests).
- NVIDIA NIM (--purpose "wreck gate3 wreck-submit design review" --task-class "design-review"): HTTP 503 Service temporarily overloaded. Logged; proceeded on Cerebras+Groq per protocol.

## Questions and dispositions
- Q1 (evidence failure handling): Cerebras A, Groq A → ADOPTED A. A failed evidence run attaches NO evidence; the governor's own EVIDENCE-01 gate rejects and seals the rejection. The bin's report still records the failing run's command/exit/counts/digest — nothing hidden. (Option C — attaching failing output as passing evidence — rejected by both lanes as unsafe: the governor only checks digest non-emptiness.)
- Q2 (mode=disabled semantics): Groq A (decide-only dry run, distinct exit code); Cerebras leaned B (refuse to run) in unfinished reasoning — DISSENT RECORDED. ADOPTED A: "disabled" disables the autonomous merge (the state-changing act), not governance itself; decide() still runs, rejections still seal, an AcceptPending is reported as would-accept with exit code 12 and nothing is merged or sealed-as-accepted (the governor API cannot seal an unmerged accept — option C is impossible without forking protocol semantics, which the brief forbids).
- Q3 (structure): new workspace member `wreck-submit` (lib.rs pipeline + main.rs thin CLI + tests/acceptance.rs). No objection from Groq; Cerebras did not reach it. Adopted.
