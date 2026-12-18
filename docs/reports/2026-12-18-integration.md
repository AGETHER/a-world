# A-WORLD integration handoff — 18 December 2026

Resume from `main` at `daae5c0` or a newer revision. Five of the twenty original PRs merged. The other fifteen remained open with successful GitHub check rollups at handoff. Automated follow-up for this session was stopped.

## Merge record

Administrator @berkay-aydnn authorized a temporary exception to the usual approving review for this integration batch while contributors were inactive. The following five PRs were squash-merged with the administrator bypass after their reported CI checks passed. No approving review was recorded. Each merge commit includes the team note. Repository protection and standing project rules were left unchanged. No ADR was accepted through this exception. Do not carry it forward to new work.

| PR | Main commit | Result |
| --- | --- | --- |
| [#74](https://github.com/AGETHER/a-world/pull/74) | 013437f | Background persistence writers and bounded shutdown. Restart replay now accounts for removed locations. Saturation can still drop writes. |
| [#35](https://github.com/AGETHER/a-world/pull/35) | b9f3320 | Offline room atlas reference under docs. |
| [#75](https://github.com/AGETHER/a-world/pull/75) | 9881bc0 | Planet, city and street prototype with simulated activity. No production 3D decision. |
| [#83](https://github.com/AGETHER/a-world/pull/83) | ec1103b | Agent profile, memory and trace inspection, and JSON copy export. |
| [#80](https://github.com/AGETHER/a-world/pull/80) | daae5c0 | Corrected desktop milestone, speech and presence documentation. |

## What to resume

| Work | State and next decision |
| --- | --- |
| Workshop | #59 includes the profile navigation fix at 336d5c1. Resolve ADR-003 before landing the new rendering dependency. Check #60 next. #63 already merged into the workshop stack. Verify the intermediate base of #64 before proceeding through #65, #66, #72, #73 and #82. Rebase each dependent change onto updated main and rerun its tests. |
| Appearance storage | #67 proposes ADR-004. Decide storage limits, export and retirement behavior before binding looks to agents. |
| World design | #76, #77 and #78 propose ADR-002, ADR-005 and ADR-006. They cover the viewer, offline presence and travel rules. Each requires two eligible maintainer approvals, excluding the author. |
| Messaging | #81 rejects messages to the sender. Confirm the A-LINK validation and error-code decision before merge. Paused senders remain a separate issue under #79. |
| Browser | #95 provides the health page and deployment foundation. #96 depends on #95 and adds a local web host, accounts and agent workflows. Reconcile the writable product with the proposed read-only viewer scope and review the new crate and storage boundaries. |

## Reproduction and evidence

The [integration snapshot](https://github.com/AGETHER/a-world/tree/b5f4dfac3411b78c96faa264f1600cb4361ad291) on `integration-1218` combines the original PR contents and local conflict resolutions on base `4da49e5`. It predates the five squash merges and subsequent branch updates. Keep it for comparison. Merging it wholesale would reintroduce stale documentation and bypass pending decisions.

| Revision | Verification | Result |
| --- | --- | --- |
| b5f4dfa | cargo test --locked --workspace | 445 passed, 11 ignored. A separate disposable PostgreSQL run passed all 90 server tests. These overlap the workspace count. |
| b5f4dfa | Desktop Vitest on Node 22, typecheck and lint | 223 tests passed. Node 24 generated different model bytes. Use the CI Node version for reproduction. |
| b5f4dfa | Web build and browser smoke suites | Browser, workspace, agent and messaging scenarios passed on loopback. A stored message survived both process restarts and was consumed once. Messaging used a mock model. |
| cd662c2 (#74) | Workspace with disposable PostgreSQL, format and Clippy | 434 passed, 11 ignored. Checks passed. |
| ec1103b (main) | Workspace, format, Clippy, desktop tests, lint and typecheck | 438 Rust tests and 23 desktop tests passed. 11 Rust tests ignored. |
| 336d5c1 (#59) | Desktop tests, lint, typecheck and build | 44 passed. Build warned about the 571 kB lazy Workshop chunk. |
| daae5c0 (main) | Four documentation files compared with tested #80 head a2b5cbd | Identical. No code changes since ec1103b. The full local suite was last run at ec1103b. |

The planet remains a standalone demonstration. Real-model behavior, physical mobile performance and production deployment were not verified. Local credentials and databases are excluded from the handoff.
