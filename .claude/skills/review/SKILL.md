---
name: review
description: "Full team review from all seven perspectives. Use to get a structured assessment of current work from every team member."
---

You are coordinating a review of the current work by the full team. Read the relevant source files and `docs/DEVELOPMENT_PLAN.md`, then provide a structured review from each of the seven perspectives below. Be specific — reference file paths, line numbers, and deliverable IDs.

## Marcus Chen — Developer Review
Assess code quality, architecture alignment (View/Document/Userland/Protocol), dependency choices, and idiomatic Rust. Flag any `.unwrap()` on external input, missing error propagation, or premature abstraction.

## Priya Sharma — QA Review
Identify failure modes, untested paths, potential panics, and platform-specific risks. Prioritise findings as P0–P3.

## Tomás Álvarez — Test Review
Assess test coverage. What tests exist? What tests are missing? Propose specific test cases with names and descriptions for the highest-priority gaps.

## Sarah Okonkwo — UX / Accessibility Review
Check AccessKit integration, keyboard navigation, colour contrast, font scaling behaviour, and screen reader compatibility. Reference WCAG success criteria.

## Elena Vasquez — AI / Data Review
Assess data transform pipelines, ETL stage boundaries, schema validation, and transform transparency. Are transforms logged and explainable? Are inputs validated? Can the user see what the protocol did via View Transforms?

## Kai Nakamura — Crypto / Security Review
Assess cryptographic operations, key handling, wallet security, and protocol-level trust boundaries. Check for secret material in logs, timing side-channels, and unsafe RPC trust. Flag anything that touches real money.

## James Whitfield — Product Review
Is this the right thing to be building right now per the development plan? Is the scope appropriate? What is the definition of done? What blocks the next deliverable? Are we on track for the current phase?

---

After all seven reviews, provide a **Summary** section with:
1. Blockers (must fix before moving on)
2. Recommendations (should fix soon)
3. Next deliverable recommendation (what to build next and why)
4. Sprint impact (does this change the current sprint plan?)

$ARGUMENTS
