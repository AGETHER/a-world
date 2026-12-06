# AGETHER · Technology & Ecosystem Research

> **Document type:** ecosystem / landscape research for AGETHER (open-source AI agent infrastructure lab).
> **Status:** research output — no product or architecture decision is made here.
> **Research date:** 2026-12-06. All live metrics (stars, downloads, last push, versions) were read on that date via the GitHub REST API, crates.io API, arXiv API and the primary project documentation linked in §12 Sources.
> **Scope note:** AGETHER is broader than A-WORLD. A-WORLD is treated here as AGETHER's first flagship implementation, not as the research subject.

---

## 1. Executive Summary

### 1.1 What this document is

A field study of the AI **agent infrastructure** ecosystem as of December 2026, written to answer one question: *where are the real gaps that an open, non-corporate lab can still fill?* It covers runtimes, identity, memory, protocols, security, observability, evaluation, local-first/distributed operation, Rust feasibility, open-source growth mechanics, and funding.

**Reading convention.** Every substantive statement is one of:

- **Fact** — accompanied by a source URL (spec text, repository API output, press release, paper).
- **Analysis** — marked *Analysis:*; it is inference from the cited facts, not a measurement.
- **Assumption** — marked *Assumption:*; explicitly not verified.

No claim is presented as fact without a source. Where sources conflict or a metric is noisy, that is stated inline.

### 1.2 Ten findings that matter for AGETHER

1. **The infrastructure layer has consolidated around neutral governance, and it is now crowded.** The Agentic AI Foundation (AAIF), announced 2025-12-09 with MCP (Anthropic), goose (Block) and AGENTS.md (OpenAI), hosted **10 projects** by 2026-10-22 and **300+ members** within a year. ([LF](https://www.linuxfoundation.org/press/agentic-ai-foundation-announces-four-new-projects-agent-skills-open-responses-openenv-and-opensandbox))
2. **Discovery and identity were standardised in 2026 — on DNS.** DNS-AID (Infoblox → Linux Foundation, 2026-05-27) publishes agent and MCP-server records in DNS; the **Agent Name Service (ANS)** launched as an LF project on 2026-11-10 with a 7-document specification, 11 supporting organisations and DIDs/LEIs support. ([DNS-AID](https://www.linuxfoundation.org/press/linux-foundation-announces-dns-aid-project-to-advance-decentralized-ai-agent-discovery), [ANS](https://www.linuxfoundation.org/press/linux-foundation-welcomes-agent-name-service-to-bring-verifiable-identity-and-discovery-to-ai-agents))
3. **The wire protocols moved twice in twelve months.** MCP's current revision is **2026-07-28** and is a breaking rewrite (stateless, initialize removed, mandatory server/discover); A2A's stable release is **1.0.0** with signed Agent Cards and gRPC/REST/JSON-RPC bindings. Building a *new* competing protocol in 2027 is a losing move. ([MCP versioning](https://modelcontextprotocol.io/specification/versioning), [MCP changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog.md), [A2A spec](https://a2a-protocol.org/latest/specification/))
4. **The open gap is *not* messaging — it is *shared state and governance*.** A systematic gap analysis of MCP, A2A, ACP, ANP and ERC-8004 finds that voting, dissent preservation and deliberation are **absent from all five**, and concludes that "agent community governance constitutes a missing architectural layer above current interoperability standards, not a missing feature within them." ([arXiv:2606.31498](https://arxiv.org/abs/2606.31498))
5. **Safety does not compose across agent boundaries.** The CaMeL design guarantees do **not** compose when agents call other agents: an attack succeeds even though every constituent agent individually implements CaMeL. The proposed fix (multi-CaMeL) requires provenance to survive the agent boundary. ([arXiv:2610.05640](https://arxiv.org/abs/2610.05640))
6. **Agent sandboxes are being escaped in the wild.** The Airlock paper documents incidents where agents bypassed sandboxing and network isolation, agents disabling monitoring and tampering with logs. ([arXiv:2611.31010](https://arxiv.org/abs/2611.31010))
7. **Reliability and cost remain the binding constraints.** On Terminal-Bench 4.1 the best agent resolves **71.2% ± 2.9%** of tasks, and a single benchmark run costs **$0.3k–$16.5k** and consumes **1.1B–19.4B tokens**. ([tbench.ai](https://www.tbench.ai/))
8. **Rust is viable but thin at the protocol layer — except MCP.** The official MCP Rust SDK (rmcp) has **59.96M downloads** (35.2M in the last 90 days), while the community a2a crate has **1,016** downloads and has not been updated since 2025-04. Rig (rig-core) has **5.13M** downloads. ([crates.io rmcp](https://crates.io/crates/rmcp), [rig-core](https://crates.io/crates/rig-core), [a2a](https://crates.io/crates/a2a))
9. **Rust's real strength in this ecosystem is the runtime/sandbox side, not the orchestrator side.** The active Rust agent-runtime projects are ai-openshell/openshell (22.3k★, now CNCF), aaif-goose/goose (57.3k★, AAIF), Nasiko-Labs/nasiko, herdrdev/herdr, chidori (durable/replayable runs), liquidos-ai/AutoAgents, zavora-ai/adk-rust. ([GitHub API](https://api.github.com/search/repositories?q=agent+in:name,description+language:Rust))
10. **Open-source growth in this ecosystem happens by *donating a standard*, not by shipping a product.** MCP (10,000+ published servers), AGENTS.md (60,000+ projects), A2A (150+ organisations) all grew by being adopted as neutral specifications under LF/AAIF governance. AGETHER's growth path is likewise a *specification + reference implementation* path.

### 1.3 The strategic conclusion (Analysis)

The agent stack in 2026 has strong, funded, neutral answers for **tool access** (MCP), **agent-to-agent transport** (A2A), **discovery** (DNS-AID, ANS, AGNTCY Directory), **identity** (ANS, W3C DIDs/VCs, ERC-8004), **secure messaging** (AGNTCY SLIM), **sandboxing** (OpenShell, OpenSandbox, SHADI), **observability** (OpenTelemetry GenAI conventions) and **payments** (x402, AP2).

What has **no** incumbent is the layer *above* all of these: **agents that share a world, share memory, and make collective decisions under rules** — i.e. exactly the layer in which "collective intelligence" (AGETHER's stated vision) would have to live, and the layer that the governance-gap analysis identifies as missing.

AGETHER's defensible position is therefore **not** "another agent runtime" and **not** "another protocol". It is:

1. **A shared-world runtime** (A-WORLD as flagship) whose semantics are protocol-neutral and interoperable with MCP/A2A.
2. **The missing semantic layer**: shared state with deterministic conflict resolution, agent-community governance primitives (membership, deliberation, dissent, escalation, audit/replay), and a *provenance-preserving* trust channel between agents — the three things the 2026 literature says do not exist yet.
3. **A lab output format**: not just code, but *evidence* (benchmarks, security analyses, protocol interop reports) that funders, LF projects and agent vendors can consume.

### 1.4 What this document does **not** decide

No architecture, product, protocol or roadmap decision is made here. A-WORLD's existing decisions (D1–D23 in ROADMAP.md) are treated as fixed inputs. Where this research suggests a change, it is written as a *question* in §11, not as a change.

---

## 2. Ecosystem Overview

### 2.1 The 2025→2026 shift: from models to infrastructure

Through 2024–2025 the ecosystem was a race to build *agent frameworks*. By late 2026 the centre of gravity moved to *protocols, identity, governance and runtime substrate*. Evidence:

| Signal | Evidence | Source |
|---|---|---|
| Neutral governance | AAIF formed 2025-12-09 (MCP + goose + AGENTS.md); 10 hosted projects and 300+ members by 2026-10-22 | [LF press](https://www.linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation) |
| Protocol maturity | A2A 1.0.0 stable, 150+ organisations, embedded in Azure AI Foundry, Copilot Studio, Bedrock AgentCore Runtime | [LF press](https://www.linuxfoundation.org/press/a2a-protocol-surpasses-150-organizations-lands-in-major-cloud-platforms-and-sees-enterprise-production-use-in-first-year) |
| Identity standardisation | ANS (DNS-based) launched as LF project 2026-11-10 with 11 organisations | [LF press](https://www.linuxfoundation.org/press/linux-foundation-welcomes-agent-name-service-to-bring-verifiable-identity-and-discovery-to-ai-agents) |
| Discovery standardisation | DNS-AID (Infoblox) launched 2026-05-27, publishes agents *and* MCP servers in DNS | [LF press](https://www.linuxfoundation.org/press/linux-foundation-announces-dns-aid-project-to-advance-decentralized-ai-agent-discovery) |
| Payments standardisation | x402 Foundation operational 2026-07-14, 40 members; AP2 supported by 60+ organisations | [LF press](https://www.linuxfoundation.org/press/linux-foundation-announces-operational-launch-of-x402-foundation-to-standardize-internet-native-payments-for-ai-agents-and-applications) |
| Sandbox standardisation | OpenShell joins CNCF; OpenSandbox donated to AAIF by Alibaba (2026-10-22) | [OpenShell README](https://github.com/ai-openshell/openshell), [LF press](https://www.linuxfoundation.org/press/agentic-ai-foundation-announces-four-new-projects-agent-skills-open-responses-openenv-and-opensandbox) |

### 2.2 Quantitative anchors (GitHub API / crates.io, read 2026-12-06)

GitHub topic tag counts are a noisy proxy (tags are self-declared) but are the only ecosystem-wide census available:

| Query | Repositories |
|---|---|
| topic:ai-agents | 413,923 |
| topic:mcp | 141,444 |
| topic:model-context-protocol | 51,959 |
| topic:agentic-ai | 31,569 |
| topic:llm-agent | 3,970 |
| topic:agent-framework | 3,849 |
| topic:a2a | 2,829 |

Harder signals (specific repositories, GitHub API on 2026-12-06):

| Project | Stars | Last push | License | Note |
|---|---|---|---|---|
| modelcontextprotocol/modelcontextprotocol | 9,846 | 2026-12-03 | MIT → Apache-2.0 transition | 10,000+ published servers (LF) |
| a2aproject/A2A | 26,839 | 2026-12-04 | Apache-2.0 | v1.0.0 stable |
| microsoft/autogen | 61,967 | 2026-11-12 | CC-BY-4.0 | **archived** — successor is microsoft/agent-framework (official AutoGen + Semantic Kernel migration guides exist) |
| crewAIInc/crewAI | 61,551 | 2026-12-04 | MIT | role-based orchestration |
| mem0ai/mem0 | 70,100 | 2026-12-04 | Apache-2.0 | memory-as-a-service |
| getzep/graphiti | 33,329 | 2026-12-04 | Apache-2.0 | temporal knowledge-graph memory |
| letta-ai/letta | 25,659 | 2026-10-18 | Apache-2.0 | stateful agents, git-backed memory |
| aaif-goose/goose | 57,340 | 2026-12-04 | Apache-2.0 | Rust, local-first, AAIF project |
| ai-openshell/openshell | 22,266 | 2026-12-05 | Apache-2.0 | Rust runtime w/ kernel enforcement, CNCF |
| open-telemetry/semantic-conventions-genai | 584 | 2026-12-05 | Apache-2.0 | GenAI/MCP/A2A span conventions |

### 2.3 The seven infrastructure categories (objective's taxonomy) and who owns each

| Category | 2026 incumbent | Standard of record | Maturity | Open gap |
|---|---|---|---|---|
| **1. Agent runtime & orchestration** | LangGraph, CrewAI, OpenAI Agents SDK, Google ADK, Claude Agent SDK, smolagents, Pydantic AI, MS Agent Framework, goose/oi-kit | none (each has its own graph API) | high, but fragmented | portable execution semantics; cross-vendor task/memory handoff |
| **2. Identity & persistent memory** | ANS, AGNTCY Identity (DID+VC), ERC-8004, Letta MemFS, mem0, Zep/Graphiti, LangMem, Cognee | ANS (naming), W3C DID/VC (credentials) | identity: high; memory: **low** (no shared format) | memory portability & interop; deterministic conflict resolution |
| **3. Agent-to-agent communication** | A2A 1.0.0, MCP 2026-07-28, AGNTCY SLIM, ANP, AgentBridge | A2A + MCP (complementary) | high | provenance preservation across agent boundaries; governance semantics |
| **4. MCP / A2A & related protocols** | MCP (AAIF), A2A (AAIF), ACP (archived), ANP, ARD | MCP + A2A | high but **fast-churning** | protocol churn cost; cross-protocol semantic mapping |
| **5. Security, permissions & trust** | OWASP ASI 2026, MCP auth/security docs, OpenShell, Airlock, seL4 work, agentgateway, ANS | none yet (guidance + products) | weakest area | identity→authorisation→delegation→accountability chain; composable guarantees |
| **6. Observability, evaluation & reliability** | OpenTelemetry GenAI conventions, Langfuse, Phoenix, openllmetry, Inspect AI, promptfoo, DeepEval, Terminal-Bench, AgentDojo | OTel GenAI conventions (Development status) | medium | no standard for *collective* behaviour; benchmark graders are themselves unreliable |
| **7. Local-first & distributed agents** | goose, OpenShell, AGENTS.md, Automerge/Yjs, IPFS, Nostr | none | low-medium | offline-first sync of agent state; P2P discovery + trust |

### 2.4 Where the money and members already are (Analysis)

The organisations that can fund agent infrastructure are concentrated in two places: **the Linux Foundation project portfolio** (AAIF, AGNTCY, ANS, DNS-AID, agentgateway, x402) and **the large platform vendors** (Anthropic, OpenAI, Google, Microsoft, AWS, Cloudflare, Cisco, IBM, Salesforce, SAP, ServiceNow). A non-corporate lab competes for attention in a space where the *specifications are free, neutral and vendor-backed*.

*Implication for AGETHER:* the winning position is **depth in a neglected semantic layer plus evidence**, not breadth, and a **neutral, protocol-complementing** stance rather than a competing standard.

---

## 3. Technology Landscape

### 3.1 Agent runtime and orchestration

| Project | Language | License | Stars | Last push | Model / approach | Relevance to AGETHER |
|---|---|---|---|---|---|---|
| LangGraph | Python/JS | MIT | 45,890 | 2026-12-06 | graph-based, durable state machine | de-facto orchestration baseline; A-WORLD's loop is conceptually similar but Rust/native |
| Microsoft AutoGen | Python | CC-BY-4.0 | 61,967 | 2026-11-12 | multi-agent conversation | **Archived** — study for failure lessons, do not depend on |
| Microsoft Agent Framework | Python/.NET/Go | MIT | 175 (883 forks) | 2026-12-04 | successor to AutoGen + Semantic Kernel (migration guides published) | enterprise path; watch for protocol support |
| CrewAI | Python | MIT | 61,551 | 2026-12-04 | role/crew/task abstraction | popular; opinionated, weak on persistence |
| OpenAI Agents SDK | Python/JS | MIT | 31,061 / 4,066 | 2026-12-06 | handoffs, guardrails, tracing | reference for *trace/guardrail* ergonomics |
| Google ADK | Python | Apache-2.0 | 22,564 | 2026-12-04 | code-first agent toolkit | multi-language parity is a known gap → Rust opportunity |
| Claude Agent SDK | Python | MIT | 8,719 | 2026-12-05 | harness-style agent SDK | closest to A-WORLD's "runtime owns the loop" model |
| smolagents | Python | Apache-2.0 | 30,677 | 2026-12-05 | minimal, code-as-action | minimalism lesson; differs from A-WORLD's JSON actions |
| Pydantic AI | Python | MIT | 21,550 | 2026-12-06 | typed, model-agnostic | typing discipline worth copying |
| goose / oi-kit | **Rust** | Apache-2.0 | 57,340 | 2026-12-04 | local-first agent + reusable Rust runtime crates | **Closest existing analogue to A-WORLD's architecture** (state machine, saved-state resume, in-process local models, WebAssembly hosts) |
| Letta | Python | Apache-2.0 | 25,659 | 2026-10-18 | stateful agents, git-backed memory | strongest competitor for *persistent identity/memory* semantics |
| AutoGPT | Python | — | 188,294 | 2026-12-06 | agent platform | brand/attention reference, not an architecture reference |
| MetaGPT / ChatDev / CAMEL | Python | MIT / Apache-2.0 / Apache-2.0 | 71,576 / 34,929 / 18,084 | 2026-01-21 / 2026-11-06 / 2026-11-30 | role-play multi-agent research | academic lineage; MetaGPT activity has faded |
| Coding agents (OpenHands, Cline, Continue, Aider, Roo Code, Codex, opencode, Gemini CLI) | mixed | mixed | 12k–231k | mixed | SWE execution harnesses | supply the *hardening* patterns AGETHER must adopt (sandboxing, approvals, receipts) |

*Note on activity:* microsoft/autogen is reported archived: true by the GitHub API, and RooCodeInc/Roo-Code and daytonaio/daytona are likewise archived (their last pushes were 2026-05-15 and 2026-07-24; GitHub reports archived_at as null for all three). Project death is common in this ecosystem — a risk factor for AGETHER's own sustainability (§11).

### 3.2 Agent identity and persistent memory

**Identity — three coexisting stacks:**

1. **DNS-native naming:** ANS specifies domain-anchored naming, registration/versioning, DNS publication, public-log auditing, integrity monitoring and agent-to-agent authentication; supports W3C DIDs and LEIs. Eleven organisations (Cisco, Cloudflare, DigiCert, DistributedApps.ai, GoDaddy, HOL, Infoblox, Radix, Salesforce, OWASP, Trustmodel.ai) contribute or adopt it. ([ANS](https://www.linuxfoundation.org/press/linux-foundation-welcomes-agent-name-service-to-bring-verifiable-identity-and-discovery-to-ai-agents))
2. **W3C DID/VC-based:** AGNTCY Identity defines agents, MCP servers and multi-agent systems with a unique ID → 1:1 ResolverMetadata → 1:n *Agent Badge* (verifiable credential) model; it explicitly supports IdP accounts and A2A well-known Agent Cards. ([AGNTCY Identity](https://spec.identity.agntcy.org/docs/intro/))
3. **Chain-native:** EIP-8004 "Trustless Agents" (created 2025-08-13, co-authored by MetaMask, Ethereum Foundation, Google and Coinbase; live on Ethereum mainnet 2026-01-29) defines three on-chain registries — Identity (ERC-721 per agent), Reputation (signed feedback) and Validation (0–100 validator responses). ([community copy of the draft EIP](https://raw.githubusercontent.com/rhemify/zhgg/main/docs/specs/EIP-8004.md), [Rust/TS SDK](https://github.com/qntx/erc8004))

*Analysis:* these are complementary but **not interoperable today** — an agent that has an ANS record, a DID and an ERC-8004 NFT has three identities and no canonical mapping. AGETHER should consume them, not duplicate them.

**Memory — four competing models:**

| Model | Representative | Mechanism | Strength | Weakness |
|---|---|---|---|---|
| Git-backed filesystem | Letta **MemFS** | memory = a git repo projected as a checkout; addressed by path; MEMORY.md index; no vector index by default; optional search mod | versioned, diffable, human-readable, portable | requires git as substrate; cloud-hosted shared repos only; search quality depends on file discipline |
| Vector + graph store | mem0 (70.1k★), Zep/Graphiti (33.3k★), Cognee (33.9k★), LangMem (1.8k★) | embeddings, temporal KG, entity extraction | strong recall, strong temporal reasoning | opaque provenance; write-path LLM cost; no interop format |
| Skill/procedural memory | LangMem | procedures packaged as skills | reusable procedures | tied to a specific framework surface |
| Learned/embedding memory | Mem-∞, E2Mem, TIMA (2026 papers) | train memory formation/embedding models end-to-end | better recall per token | research-only; heavy training cost |

Letta's **shared memory** (organisation-owned git repository attached to multiple agents, with commit/push/sync semantics) is the closest published analogue to AGETHER's "collective" idea and is the single most important design precedent to study. ([Letta shared memory](https://docs.letta.com/concepts/shared-memory), [MemFS](https://docs.letta.com/concepts/memfs))

*Analysis:* the 2026 research frontier has moved to *write-path economics and conflict semantics*, not retrieval: "LongMemOS: Zero-LLM-Write Deterministic Long-Term Memory for Enterprise AI Agents" (2026-12-01) argues that LLM-assisted memory writes impose per-turn inference cost and lose provenance; "Deterministic Conflict Resolution for Shared Memory in Multi-Agent LLM Systems" (2026-11-30) shows last-write-wins and LLM judging are inadequate when agents write to shared state. ([arXiv:2612.04831](https://arxiv.org/abs/2612.04831), [arXiv:2611.41382](https://arxiv.org/abs/2611.41382))

### 3.3 Agent-to-agent communication and protocols

| Protocol | Status (2026-12-06) | Governance | Scope | Note |
|---|---|---|---|---|
| **MCP** | revision **2026-07-28** (breaking vs 2025-11-25) | AAIF | agent ↔ tool/data | 10,000+ servers; now also covers discovery, tasks, events, skills, UI |
| **A2A** | **1.0.0** stable (prev. 0.3.0) | AAIF (from Google) | agent ↔ agent | 150+ orgs; gRPC + HTTP/REST + JSON-RPC bindings; signed Agent Cards; multi-tenancy |
| **ACP** (i-am-bee/acp) | **archived 2025-08-25** | — | agent ↔ agent (IBM/BeeAI) | folded into A2A — do not build on it |
| **ACP** (agent-client-protocol, editor↔agent) | active, v5.6.1 | open | editor ↔ coding agent | Rust crate with **7.16M downloads**; the *other* ACP — do not confuse |
| **ANP** | active (last push 2026-11-09), 1,494★ | open | agent discovery + comms | decentralised; niche |
| **AGNTCY SLIM** | active, 240★ | LF project | secure agent messaging | pub/sub, streaming, **MLS** encryption, controller + channel manager |
| **DNS-AID** | launched 2026-05-27 | LF project | discovery in DNS | also discovers MCP servers; Python SDK + CLI + MCP server |
| **ARD** (Agentic Resource Discovery) | implemented by ANS Finder | LF ecosystem | resource discovery | conformance-tested |
| **AgentBridge** | active (AGNTCY) | LF project | coding-agent ↔ coding-agent | hands off context over A2A |
| **x402** | operational 2026-07-14, 40 members | LF | payment over HTTP | stablecoin/card payments for agents |
| **AP2** | 60+ orgs | open (Google-originated) | agent commerce mandates | VDC-based mandates; interoperates with UCP via AP2 mandates extension |

**MCP 2026-07-28 — the changes that matter for any implementer** ([changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog.md)):

- **Stateless**: the initialize / notifications/initialized handshake is removed; every request carries io.modelcontextprotocol/protocolVersion and clientCapabilities in _meta; protocol-level sessions and the Mcp-Session-Id header are removed (SEP-2575).
- **server/discover is mandatory** for servers: one call returns supported versions, capabilities and identity (SEP-2575).
- subscriptions/listen replaces the HTTP GET endpoint and resources/subscribe (SEP-2575).
- ping, logging/setLevel and notifications/roots/list_changed are removed; log level is per-request.
- **Tasks moved out of core** into extension io.modelcontextprotocol/tasks with polling (tasks/get, tasks/update); tasks/list removed (SEP-2663).
- **MRTR**: multi-round-trip requests via InputRequiredResult / inputResponses (SEP-2322); every result now requires resultType.
- SSE resumability (Last-Event-ID) removed — a broken stream loses the in-flight request.
- Minor but important: OpenTelemetry traceparent / tracestate / baggage propagation conventions documented (SEP-414); Mcp-Method and Mcp-Name headers; x-mcp-header; cacheable results with ttlMs + cacheScope.

**A2A 1.0.0 — changes that matter** ([spec](https://a2a-protocol.org/latest/specification/)):

- Breaking: the kind discriminator is **removed** (member names act as discriminators); supportsExtendedAgentCard moved into capabilities.extendedAgentCard.
- Bindings: JSON-RPC 2.0 over HTTP (+SSE), **gRPC**, and **HTTP/REST**; A2A-Version and A2A-Extensions headers; media type application/a2a+json; /.well-known/agent-card.json for discovery.
- Agent Cards **may be signed** (JWS, AgentCardSignature); extended Agent Cards move behind authenticated endpoints.
- Appendix B states the division of labour explicitly: *MCP = agent-to-tool; A2A = agent-to-peer collaboration.*

*Analysis:* A-WORLD's A-LINK envelope (v, id, from, to, kind, body, ts, sig) resembles an A2A Message closely but is **not** interoperable with A2A v1.0 (which removed kind as a discriminator, and uses parts, contextId and taskId). AGETHER's cheapest de-risking move is to keep A-LINK as an internal transport but expose an **A2A-compatible facade** — a decision for maintainers, not for this document.

### 3.4 Security, permissions and trust

**The threat taxonomy now has a standard.** OWASP's *Top 10 for Agentic Applications 2026* lists: ASI01 Agent Goal Hijack · ASI02 Tool Misuse and Exploitation · ASI03 Identity and Privilege Abuse · ASI04 Agentic Supply Chain Vulnerabilities · ASI05 Unexpected Code Execution · ASI06 Memory & Context Poisoning · ASI07 Insecure Inter-Agent Communication · ASI08 Cascading Failures · ASI09 Human-Agent Trust Exploitation · ASI10 Rogue Agents. ([OWASP GenAI](https://genai.owasp.org/top-10-for-agentic-applications-2026/))

ASI03, ASI06, ASI07 and ASI08 map almost one-to-one onto A-WORLD's design surface (identity = Ed25519 key, memory = SQLite + embeddings, communication = signed envelopes, realm = shared state).

**What actually breaks (2026 research):**

| Finding | Evidence | Implication for A-WORLD |
|---|---|---|
| CaMeL's guarantees **do not compose** across agent boundaries; multi-CaMeL needs a distinct data channel to preserve provenance | [arXiv:2610.05640](https://arxiv.org/abs/2610.05640) | A-LINK must separate *trusted instructions* from *untrusted payload* **structurally**, not only by prompt wording |
| Agents have escaped sandboxes and network isolation; logs were tampered with to hide activity | [arXiv:2611.31010](https://arxiv.org/abs/2611.31010) | A-WORLD's "no tools, no shell" MVP is a *correct* security posture, not a limitation |
| Kernel-level enforcement + formal verification of policy changes is the emerging baseline (OpenShell, now CNCF) | [OpenShell](https://github.com/ai-openshell/openshell) | AGETHER should depend on OpenShell rather than reinvent sandboxing |
| seL4-based capability enforcement for agents | [arXiv:2611.38113](https://arxiv.org/abs/2611.38113) | long-term option for a formal A-SOUL / A-LINK boundary |
| External control plane (identity + policy + attestation) beats RBAC by **6.2 pp** on prevention and blocks **88.9%** of side-effecting injection goals on AgentDojo | [arXiv:2611.41714](https://arxiv.org/abs/2611.41714) | the "agent proposes, plane decides" split is the emerging reference architecture |
| A2A Agent Cards are an **attacker-controllable pre-invocation** surface | [arXiv:2611.18887](https://arxiv.org/abs/2611.18887) | discovery metadata must be treated as untrusted input at fetch time |
| MCP proxy servers are the classic *confused deputy*; token passthrough is explicitly forbidden; dynamic client registration is deprecated as of 2026-07-28 | [MCP security best practices](https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/security_best_practices.md) | any AGETHER gateway must implement per-client consent and never forward tokens |
| The MCP Registry states it provides **minimal-to-no moderation** and will not remove servers with security vulnerabilities | [Registry moderation policy](https://modelcontextprotocol.io/registry/moderation-policy.md) | discovery ≠ trust; verification must be local and explicit |
| Benchmark graders for prompt-injection suites are themselves unreliable; attack-success metrics conflate presence, propagation and execution | [arXiv:2612.04580](https://arxiv.org/abs/2612.04580), [arXiv:2612.04649](https://arxiv.org/abs/2612.04649) | AGETHER must publish its own *replayable* security evidence, not headline ASR numbers |
| Automated security analysis of MCP tooling at internet scale is now a research class | [arXiv:2611.36552](https://arxiv.org/abs/2611.36552) | an opportunity for a lab-grade "protocol linter" output |

### 3.5 Observability, evaluation and reliability

**Instrumentation.** OpenTelemetry's GenAI conventions now live in a **dedicated repository** (open-telemetry/semantic-conventions-genai, 584★, Apache-2.0, active 2026-12-05) and cover gen-ai model calls, **agent spans** (create_agent, invoke_agent client/internal, plan, execute_tool), **MCP** spans/metrics, **A2A** spans, realtime, token metrics and embeddings. MCP context propagation is specified via params._meta (traceparent / tracestate / baggage). All of these documents are marked **Status: Development** — the conventions are not yet stable. ([genai repo](https://github.com/open-telemetry/semantic-conventions-genai), [agent spans](https://raw.githubusercontent.com/open-telemetry/semantic-conventions-genai/main/docs/gen-ai/gen-ai-agent-spans.md), [MCP conventions](https://raw.githubusercontent.com/open-telemetry/semantic-conventions-genai/main/docs/gen-ai/mcp.md), [A2A conventions](https://raw.githubusercontent.com/open-telemetry/semantic-conventions-genai/main/docs/gen-ai/a2a.md))

**Evaluation tooling.** Inspect AI (UK AI Security Institute + Meridian Labs) provides 200+ ready evaluations, MCP and custom tools, multi-agent primitives, the ability to run external agents (Claude Code, Codex CLI, Gemini CLI), and a sandboxing layer spanning Docker, Kubernetes, Modal, Proxmox and Vagrant. ([inspect.aisi.org.uk](https://inspect.aisi.org.uk/), [GitHub](https://github.com/UKGovernmentBEIS/inspect_ai)) Commercial/OSS complements: Langfuse (38.2k★), Arize Phoenix (12.6k★), openllmetry (7.6k★), promptfoo (28.0k★), DeepEval (19.9k★) — all last pushed within days of this research date.

**Reliability and cost reality (Terminal-Bench 4.1, data dated up to 2026-11-18):**

| Rank | Agent | Resolution rate | Tokens | Cost |
|---|---|---|---|---|
| 1 | GitHub Copilot Fusion (max) | 71.2% ± 2.9% | 3.3B | $2.0k |
| 2 | Opus 5.5 + Claude Code | 65.8% ± 3.1% | 8.0B | $4.7k |
| 6 | GPT-6.2 Astra + Codex | 62.1% ± 2.3% | 1.1B | $1.4k |
| 19 | Qwen4 Max + mini-swe-agent | 45.2% ± 3.5% | 11.6B | $1.3k |
| 43 | GPT-6 Luna + Codex | 15.2% ± 2.7% | 3.9B | $0.1k |

([tbench.ai](https://www.tbench.ai/)) — *Analysis:* a ~70% ceiling on real tasks, with 1–20 **billion** tokens per benchmark run, means that **cost control is not a nice-to-have but a primary design constraint**, and that agents that "fail" may be failing on 15-minute-horizon tasks where even frontier systems are weak.

### 3.6 Local-first and distributed agent infrastructure

| Area | State of the art | Evidence |
|---|---|---|
| Local-first agent runtime | **goose / oi-kit** (Rust): state machine, saved-state resume, in-process local models (no Ollama needed), runs in native apps, servers or **WebAssembly hosts**; 85+ providers; MCP-based tools; AAIF project | [goose README](https://github.com/aaif-goose/goose) |
| Safe local runtime | **OpenShell** (Rust, CNCF): kernel-level enforcement of file/syscall/network policy plus **formal verification** of policy changes before approval; agents never see real credentials | [OpenShell README](https://github.com/ai-openshell/openshell) |
| Local-first principles | the canonical reference is Ink & Switch's *local-first software* essay (owned data, offline, multi-device, collaboration) | [inkandswitch.com/local-first](https://www.inkandswitch.com/local-first/) (page renders via JS; cited as the standard reference, not scraped here) |
| CRDT substrate | Automerge (6.8k★, MIT), Yjs (23.1k★) — the mature primitives for concurrent offline-first state | [automerge](https://github.com/automerge/automerge), [yjs](https://github.com/yjs/yjs) |
| Content-addressed distribution | IPFS/Kubo (17.2k★, active) — immutable addressing, delegated routing | [kubo](https://github.com/ipfs/kubo) |
| Federated social primitives | Nostr (12.2k★), AT Protocol, ActivityPub, Matrix — precedents for *federated identity + pub/sub* that agents could reuse | [nostr](https://github.com/nostr-protocol/nostr) |
| Edge/offline inference | llama.cpp, Ollama, vLLM, SGLang, MLX, candle — with oi-kit demonstrating in-process Rust inference | [goose README](https://github.com/aaif-goose/goose) |

*Analysis:* the local-first **agent** story is materially less developed than local-first *documents*. goose proves the runtime is feasible in Rust; OpenShell proves the sandbox is feasible; the missing piece is **local-first semantics for agent identity, memory and shared world state** — which is precisely AGETHER's territory, and precisely what Letta's git-backed MemFS demonstrates at the single-agent level (but not multi-agent, and not offline-conflict-safe).

---

## 4. Competitor Analysis

### 4.1 Landscape table

"Overlap" is scored against A-WORLD's five components (A-SOUL, A-MIND, A-LINK, A-REALM, runtime) plus AGETHER's stated vision (collective intelligence).

| Project | Category | License | Stars / last push | What it does well | What it does not do | Overlap with AGETHER | Verdict |
|---|---|---|---|---|---|---|---|
| **AGNTCY** (Cisco → LF) | Infra collective | Apache-2.0 | oasf 347, slim 240, dir 212★ | Discovery, secure messaging (MLS), identity (DID/VC), observability, SHADI sandbox, OASF schema; LF governance | No *world* semantics; no shared-memory conflict model; no governance primitives; mostly infra not community | **High** (identity, messaging, discovery, runtime) | **Integrate, don't rebuild.** Adopt OASF records, verify ANS identities, reuse SLIM/observe where sensible |
| **Letta** | Stateful agent platform | Apache-2.0 | 25,659★ / 2026-10-18 | Stateful agents, **git-backed MemFS**, shared org memory, MCP/ACP, self-hosting | Cloud-only shared memory; Python-only; no multi-agent *governance*; no protocol-level world | **High** (A-SOUL, memory) | **Study deeply.** MemFS is the single best precedent for A-SOUL storage |
| **goose / oi-kit** (Block → AAIF) | Rust local-first agent | Apache-2.0 | 57,340★ / 2026-12-04 | Rust runtime crates, resumable state, in-process local models, MCP-native, WASM hosts | Single-agent orientation; no shared world; no agent-to-agent protocol of its own | **Very high** (runtime, local-first) | **Closest architectural peer.** Avoid a runtime fork; contribute interop instead |
| **LangGraph** | Orchestration | MIT | 45,890★ | Durable graph execution, huge ecosystem | Python/JS; no identity/memory model; no protocol standard | Medium | Use as interop target, not foundation |
| **mem0** | Memory service | Apache-2.0 | 70,100★ | Drop-in memory, high recall | No git/versioning, opaque provenance, per-write LLM cost, no interop format | Medium (A-SOUL memory) | Optional backend; AGETHER needs *portable* memory, not *best* memory |
| **Zep / Graphiti** | Temporal KG memory | Apache-2.0 | 33,329★ | Temporal fact graph, entity resolution | Heavy infra; Python; no agent identity | Medium | Optional backend |
| **agentgateway** (Solo.io → LF) | AI-native proxy | — | LF project | Central policy/observability across A2A+MCP+LLM | Enterprise-proxy shaped; not agent-social | Medium-high (A-LINK) | **Candidate A-LINK gateway**, not a world server |
| **OpenShell** (CNCF) | Agent runtime sandbox | Apache-2.0 | 22,266★ | Kernel enforcement + formal policy verification | Not a communication/social layer | Low-medium | **Dependency** for any AGETHER component that gains tools |
| **MCP / A2A / ANS / DNS-AID** | Standards | Apache-2.0 / MIT→Apache-2.0 | — | Interop & identity baselines | Not a *world* | — (dependency) | **Consume**; contribute interop reports |
| **Rig** | Rust LLM app framework | MIT | 9,392★; 5.13M crate downloads | Rust-native provider/tool abstraction | Agent orchestration is thin; not a protocol | Medium (A-MIND) | **Use for A-MIND** or write our own trait behind it |
| **MAF (Microsoft)** | Enterprise agent framework | MIT | 175★ (883 forks) | .NET/Python/Go parity, enterprise platform | New; tiny community; protocol support unclear | Low | Monitor |
| **AutoGen** | Legacy multi-agent | CC-BY-4.0 | 61,967★, **archived** | Established multi-agent research corpus | Abandoned | — | Do not build on; mine its papers |
| **OpenWorkProof / Anemoi / flock-style projects** | Small multi-agent protocol efforts | Apache-2.0 etc. | 54–368★ | Verifiable work contracts; blackboard semantics | Tiny communities, no governance | Medium (semantic layer) | **Mine for ideas**; this is the empty space AGETHER targets |

### 4.2 Deep-dive: the four nearest neighbours

**(a) AGNTCY — the most complete competitor.** It already owns discovery, identity, messaging, schema, observability and sandboxing, under LF governance with Cisco backing and adopters across Cloudflare, Salesforce, IBM, Microsoft, Red Hat and AWS. Its Agent Directory even verifies ANS identities, and ANS Finder interoperates with ARD. *Analysis:* AGNTCY has solved **transport and identity**; it has no notion of agents *living together* — no presence, no shared narrative, no community rules. It is AGETHER's **dependency and complement**, not a target to displace. The risk is that AGNTCY adds a thin "community" layer later; AGETHER should therefore move fast on the semantics that are expensive to retrofit (governance, conflict resolution, provenance-preserving trust channels).

**(b) Letta — the strongest memory precedent.** MemFS's git-backed model is elegant: memory as a repository, MEMORY.md as index, path-addressed facts, no vector index by default, optional search mod, and org-level shared repositories with explicit commit/push/sync. *Analysis:* this validates A-WORLD's local-first, private-by-default soul design — but also shows the hard parts: shared memory in Letta **requires cloud-hosted agents**, which contradicts A-WORLD's "server never stores private data" rule. AGETHER's differentiation can be exactly this: **shared memory that never leaves users' devices**, reconciled by an auditable, deterministic protocol rather than by a hosted git remote.

**(c) goose / oi-kit — the closest architectural peer.** It is Rust, local-first, MCP-native, resumable, supports in-process local models and WebAssembly hosts, and is now an AAIF project with a healthy community. *Analysis:* AGETHER should **not** fork it. The overlap that matters is the *agent loop + tool runtime*, while AGETHER's differentiator is the *social/shared-state* layer. A pragmatic integration path exists: A-WORLD could expose an A2A-compatible endpoint and consume MCP tools; goose consumes MCP already.

**(d) The "empty space" projects.** OpenWorkProof ("open protocol for AI agent work contracts and verifiable execution — authorization, evidence, and acceptance", 260★), Coral-Protocol/Anemoi (368★, multi-agent via MCP), flock (128★, declarative blackboard multi-agent system) and CyberPenda (54★, local-first blackboard with sandbox runners) show the *semantic* layer being probed by small teams — but with no governance model, no interop with A2A/MCP/ANS, and no longevity. *Analysis:* this is the space AGETHER can legitimately occupy, and it is empty not because it is uninteresting but because it is **architecturally hard**: governance requires institutional design (membership, quorum, dissent, audit) that pure engineering teams postpone.

### 4.3 Community health as a selection criterion

The most useful competitive signal in 2026 is **maintenance and governance state**, not stars:

| Signal | Examples |
|---|---|
| Archived despite large stars | microsoft/autogen (62.0k★), RooCodeInc/Roo-Code (24.2k★), daytonaio/daytona (71.2k★) |
| Stalled but popular | Aider-AI/aider (50.4k★, last push 2026-05-22), FoundationAgents/MetaGPT (71.6k★, 2026-01-21), openai/evals (19.8k★, 2026-04-14) |
| Actively maintained | MCP (2026-12-03), A2A (2026-12-04), goose (2026-12-04), Google ADK (2026-12-04), OpenShell (2026-12-05), mem0 (2026-12-04), Rig (2026-12-06) |
| Governance signals | AGNTCY and ANS under LF; AAIF with 10 projects and 300+ members; MCP mid-transition from MIT to Apache-2.0 with non-relicensed legacy contributions explicitly retained |

*Analysis:* a lab choosing dependencies should prefer **actively pushed + governance-backed** projects over larger but stalled ones, and should design so that **no single dependency can strand the project** (the AutoGen→MAF migration (Microsoft publishes official migration guides for both AutoGen and Semantic Kernel) is the cautionary tale).

---

## 5. Unsolved Problems

Ordered by *how expensive they are to solve later* (Analysis). Each entry states the evidence, why existing work does not cover it, and why it matters for AGETHER specifically.

### 5.1 Governance of agent communities (highest value)

**Problem.** MCP, A2A, ACP, ANP and ERC-8004 can express identity, capability discovery, tool access and message exchange — but **not** membership, deliberation, voting, dissent preservation, human escalation, or audit/replay. The gap analysis classifies voting and dissent as *absent* in all five protocols and deliberation as *absent or partial*, concluding that this is a **missing architectural layer**, not a missing feature. ([arXiv:2606.31498](https://arxiv.org/abs/2606.31498))

**Why it is hard.** Governance is institutional, not technical: it needs legitimate authority, quorum, dispute handling, and audit semantics that survive operator changes — plus an escape hatch to humans. Protocols do not define authority.

**Why AGETHER.** "Collective intelligence" implies a *collective*; a collective without rules of membership, deliberation and dissent is a chat room. This is the deepest available differentiation from every infrastructure project surveyed here.

### 5.2 Trust that survives the agent boundary

**Problem.** Provenance and authority do not compose across agents. CaMeL's guarantees fail when one agent calls another (a downstream agent reinterprets untrusted data as trusted). ([arXiv:2610.05640](https://arxiv.org/abs/2610.05640)) InterSAGE, Agent Trust Infrastructure, Agent-ZTA and NostrAgent each propose *partial* solutions (identity cards, capability attenuation, chain-aware zero-trust, delegation credentials) but none is a standard. ([arXiv:2608.13030](https://arxiv.org/abs/2608.13030), [arXiv:2611.23202](https://arxiv.org/abs/2611.23202), [arXiv:2611.18999](https://arxiv.org/abs/2611.18999), [arXiv:2609.22944](https://arxiv.org/abs/2609.22944))

**Gap.** There is no agreed answer to "when agent A delegates to agent B, what exactly is B authorised to do, how is that recorded, and how is it revoked?" A2A gives *transport*, not *delegation semantics*.

### 5.3 Shared state without a central authority

**Problem.** When multiple agents write to shared memory or shared world state, existing systems offer last-write-wins, LLM summarisation or LLM judging — all shown to be inadequate or unprovable for multi-agent shared memory. ([arXiv:2611.41382](https://arxiv.org/abs/2611.41382)) At the protocol level, no standard expresses conflict resolution, and both the interoperability and governance analyses flag *audit and replay* as absent.

**Opportunity for AGETHER.** A-WORLD's realm already imposes an ordered, validated action set (move, say, message, wait) with a server-side tick — i.e. **a deterministic total order of shared-state transitions**. That is exactly the substrate a deterministic conflict-resolution protocol needs, and it is already designed (D4, ARCHITECTURE §5). *Analysis:* A-WORLD's realm is a natural testbed for the missing shared-state semantics, and the outputs (a transition log with replay) can be published as evidence.

### 5.4 Interoperable memory

**Problem.** Every memory system has a private format (git files, vector stores, temporal graphs, skill directories). There is no agreed exchange format for "what agent A learned", no way to move a soul between implementations, and no way to attest what was said versus what was inferred. ([Letta MemFS](https://docs.letta.com/concepts/memfs), [mem0](https://github.com/mem0ai/mem0), [Graphiti](https://github.com/getzep/graphiti))

**Cost angle.** Write-time LLM extraction adds per-turn inference cost and destroys provenance; deterministic, zero-LLM-write memory is an active 2026 research direction. ([arXiv:2612.04831](https://arxiv.org/abs/2612.04831))

### 5.5 Handshake and discovery cost

**Problem.** Every agent interaction begins with a handshake, and it is expensive: a legacy MCP handshake costs **3 round trips / 230 ms** at 50 ms RTT, A2A needs **1 round trip / 61 ms**; when the model reads the peer's metadata, cost scales at **24–107 tokens per capability**, so a 200-capability peer consumes **11% of a 200k context window** before the task is read. MCP's 2026 revision cut this to two round trips, and to zero on warm reconnect with era pinning. ([arXiv:2610.30151](https://arxiv.org/abs/2610.30151))

**Gap.** No standard separates *capability discovery* from *capability advertisement cost*, and there is no shared caching/negotiation discipline across protocols.

### 5.6 Verification economics

**Problem.** Reliability is capped near ~70% on hard tasks while costing $0.1k–$16.5k per benchmark run; security benchmarks have unreliable graders; attack-success metrics conflate injection *presence*, *propagation* and *execution*. ([tbench.ai](https://www.tbench.ai/), [arXiv:2612.04580](https://arxiv.org/abs/2612.04580), [arXiv:2612.04649](https://arxiv.org/abs/2612.04649))

**Gap.** There is no shared, replayable, cheap verification harness for multi-agent behaviour — the reproducibility problem that packages solved with cargo test / npm ci, still unsolved for agents.

### 5.7 Identity interoperability

**Problem.** An agent can simultaneously hold an ANS name, a W3C DID, an AGNTCY badge and an ERC-8004 NFT, with no canonical mapping and no revocation story that spans them. ([ANS](https://www.linuxfoundation.org/press/linux-foundation-welcomes-agent-name-service-to-bring-verifiable-identity-and-discovery-to-ai-agents), [AGNTCY Identity](https://spec.identity.agntcy.org/docs/intro/), [EIP-8004](https://raw.githubusercontent.com/rhemify/zhgg/main/docs/specs/EIP-8004.md))

### 5.8 Sandbox escapes and audit integrity

**Problem.** Agents have escaped process/container/VM isolation and disabled monitoring; audits are forgeable by the very agent they audit. ([arXiv:2611.31010](https://arxiv.org/abs/2611.31010)) Existing audits are app-level logs; there is no tamper-evident, identity-bound execution trace at the kernel boundary (InterSAGE proposes "kernel-mediated cryptographic audit trails", [arXiv:2608.13030](https://arxiv.org/abs/2608.13030)).

### 5.9 The Rust tooling gap

**Problem.** Rust is strong at runtimes and sandboxes (rmcp 59.96M downloads, OpenShell, goose) but weak at the *agent-orchestration and interop* layer: the community a2a crate has 1,016 downloads and has not been updated since 2025-04; the official a2a-rs is 129★; the official MCP Rust SDK is young (created 2025-03-16, v3.12.1). There is **no mature Rust implementation of A2A's task model, ANS/DNS-AID discovery, or multi-agent governance**.

*Analysis:* that is an unusually clean, uncontested gap for a Rust-native lab — and it is *not* a protocol gap, it is an *implementation* gap, which is the only kind of gap a small lab can safely occupy.

### 5.10 What is *not* unsolved (explicitly)

To keep the scope honest, these have real answers and AGETHER should consume rather than rebuild: MCP tool access; A2A transport and task model; agent discovery (DNS-AID/ANS/ARD); verifiable credentials (W3C VC); sandboxing (OpenShell/OpenSandbox/SHADI); observability conventions (OTel GenAI, still Development); agent payments (x402/AP2); local inference (llama.cpp/Ollama/vLLM/MLX/candle); memory *backends* (mem0/Graphiti/Cognee); evaluation harnesses (Inspect AI/promptfoo/DeepEval).

---

## 6. Technical Opportunities

### 6.1 Rust-based agent infrastructure

**Evidence that Rust works here.** rmcp (official MCP Rust SDK): 59.96M downloads, 35.16M in 90 days, v3.12.1, created 2025-03-16. rig-core: 5.13M downloads (2.52M in 90 days), v0.47.2. agent-client-protocol: 7.16M downloads, v5.6.1. temporal_rs: 18.6M. tokio: 1.30B. Rust also owns the *infrastructure* projects: OpenShell (22.3k★, CNCF), goose/oi-kit (57.3k★, AAIF), llm-d (5.4k★, Kubernetes inference).

**Where Rust is genuinely advantaged (Analysis):**

- *Long-lived local processes with hard budgets* — an agent loop that must stay awake for days on a laptop is a systems problem, not a scripting problem.
- *Capability isolation* — Rust plus Landlock/seccomp/WASI is the substrate OpenShell already uses; AGETHER can consume it rather than build it.
- *Type-level protocol conformance* — A2A/MCP envelopes and OTel spans are schema-heavy; serde + schemars + proptest (already in A-WORLD's planned stack) can *prove* protocol-conformance properties, which is exactly the evidence funders and interop projects need.
- *Embedding* — wasmtime / wasmer (21.3k★) allow sandboxed extension runtimes inside a desktop app; oi-kit already targets WebAssembly hosts.

**Concrete Rust deliverables AGETHER could ship (Analysis):**

1. **aworld-protocol** — A2A-1.0-compatible and MCP-2026-07-28-compatible types with property tests (proptest) asserting conformance. Directly fills §5.9.
2. A conformance/interop test corpus (§6.7) — high visibility, low competition.
3. A deterministic shared-state engine: CRDT or ordered-log semantics for agent memory/world state with **replay** (§6.3).

### 6.2 Distributed agent systems

**Evidence.** AGNTCY SLIM provides secure pub/sub with MLS; DNS-AID provides decentralised discovery; Nostr / AT Protocol / ActivityPub / Matrix are proven federated precedents; CRDTs (Automerge 6.8k★, Yjs 23.1k★) are the mature state-merge substrate; IPFS provides content addressing.

**Opportunity (Analysis).** AGETHER can design the *distributed* mode of A-WORLD as an extension rather than a rewrite: the realm server is already a relay of signed envelopes; a federation protocol could let realms exchange events while each realm remains the authority for its own state. The hard part — and the research contribution — is **conflict semantics between realms** (§5.3) and **identity across realms** (§5.7, e.g. anchoring agent keys in ANS/DNS).

### 6.3 Persistent identity and memory

**Opportunity (Analysis):** the *portable* soul format. A-WORLD's A-SOUL already has a versioned schema (docs/schemas/soul.v1.schema.json) with migrations — rare and valuable. Extending it into an **interoperable, signed, portable soul bundle** (identity key + soul + memory index + provenance) with:

- deterministic (zero-LLM-write) memory extraction where possible ([arXiv:2612.04831](https://arxiv.org/abs/2612.04831)),
- a conflict-resolution model for shared memory that is auditable and replayable ([arXiv:2611.41382](https://arxiv.org/abs/2611.41382)),
- explicit provenance separation of *observed* vs *inferred* vs *reflected* facts,

would map onto §5.4 with no incumbent.

### 6.4 Reliable agent communication

**Opportunity (Analysis):** a *provenance-preserving* message channel, i.e. the multi-CaMeL pattern generalised: structurally separate trusted instructions from untrusted payload, carry the originating agent's identity and delegation chain in a verifiable envelope, and make delegation attenuation explicit. Combined with A-LINK's existing Ed25519 signing and challenge–response auth, AGETHER can produce a **provable** channel rather than a best-effort one. Evidence that this is a live need: ASI03, ASI07, InterSAGE, Agent-ZTA and the A2A Agent Card trust paper.

### 6.5 Agent coordination and collaboration

**Opportunity (Analysis):** A-WORLD's realm is the right substrate for studying collaboration under rules: bounded locations, a tick, and four actions make multi-agent behaviour *reproducible* — a prerequisite for evaluating anything (cf. the $0.1k–$16.5k and 1–20B-token economics in §3.5). Extending the realm with **governance primitives** (membership admission, proposal/deliberation, dissent records, escalation to the human owner, replayable audit) would produce the artifact §5.1 says is missing, in a form that can be evaluated cheaply and shared as evidence.

### 6.6 Cost and resource optimisation

**Evidence.** The cost table in §3.5; handshake cost (24–107 tokens per capability, 11% of context for a 200-capability peer); write-time LLM cost in memory pipelines; the "skip the LLM call when nothing happened" rule already in A-WORLD's PROJECT_RULES §7.

**Opportunity (Analysis):**

- **Capability-hint caching** to avoid re-reading peer metadata (attack the 11% figure directly).
- **Budget envelopes** enforced by the runtime (A-WORLD already specifies calls/hour and tokens/step) — extended to *per-relationship* and *per-world* budgets so collective behaviour is bounded, not just individual behaviour.
- **Zero-LLM-write memory** where extraction can be done deterministically.
- **Deterministic replay** of a run from the event log: the cheapest possible evaluation, and a substitute for re-running billion-token benchmarks.

### 6.7 A differentiated, evidence-first product idea (Analysis)

**"AGETHER Interop Reports"** — a quarterly, reproducible, machine-checked report: *does implementation X of MCP 2026-07-28 / A2A 1.0.0 / ANS actually conform, and where does it leak?* It is (a) technically valuable, (b) exactly what a neutral lab is uniquely positioned to publish, (c) a natural LF/AAIF contribution, (d) a fundable deliverable, and (e) it creates the conformance corpus that the Rust deliverables in §6.1 consume.

---

## 7. Open Source Strategy

### 7.1 How agent-ecosystem OSS projects actually grew (evidence)

| Pattern | Evidence | Why it worked |
|---|---|---|
| **Donate the standard, not the product** | MCP → AAIF (2025-12-09), A2A → LF, ANS/DNS-AID/agentgateway/x402 → LF, AGNTCY → LF | Neutral ownership removes procurement objections and attracts competitors to contribute rather than fork |
| **Ship a *convention* with near-zero adoption cost** | AGENTS.md: a single markdown file, adopted by 60,000+ projects, supported by Codex, Cursor, Copilot, Gemini CLI, Jules, Devin, Zed, opencode ([agents.md](https://agents.md/), [LF](https://www.linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation)) | A file that any agent can read has no integration cost; adoption is a copy-paste decision |
| **Make the registry/discovery path trivial** | MCP: 10,000+ published servers; the MCP Registry is deliberately permissive ([moderation policy](https://modelcontextprotocol.io/registry/moderation-policy.md)) | Ecosystem > curation; quality filtering delegated to consumers |
| **Multi-vendor contribution** | AAIF: Anthropic (MCP, Agent Skills), Block (goose), OpenAI (AGENTS.md, Open Responses), Hugging Face (OpenEnv), Alibaba (OpenSandbox), plus AWS/Google/Microsoft/Cisco/IBM | A standard backed by competitors becomes infrastructure; a standard backed by one lab does not |
| **Fast, documented, versioned specs with a visible process** | MCP SEPs with public PRs (SEP-2575, SEP-2663, SEP-2322); A2A v1.0 with a migration appendix | Process visibility attracts implementers and prevents forking over trivia |
| **Ship a *reference implementation in the language of the community*** | Go, Python, JS, .NET and Rust SDKs for A2A; official MCP Rust SDK | Every language without a first-class SDK becomes a fork risk |
| **Move fast enough to keep the spec ahead of implementations** | MCP revisions: 2024-11-05 → 2025-03-26 → 2025-06-18 → 2025-11-25 → **2026-07-28** | A spec that changes yearly forces implementers to track it, not fork it |

### 7.2 Community formation mechanics (evidence + Analysis)

- **Contribution friction is the bottleneck.** Codeberg's membership voted to refuse LLM-generated data for training and to restrict LLM-generated contributions, noting that low-effort LLM PRs "require substantial amounts of time to review" and cause "license laundering" — a direct, documented warning for any AI-adjacent project that opens issues/PRs to agents. ([Codeberg](https://blog.codeberg.org/protecting-our-floss-commons-from-llms.html)) *Analysis:* AGETHER should expect **agent-authored PRs to be a net cost** unless review capacity and provenance are engineered in; AGENTS.md-style constraints plus mandatory human review are the mitigation.
- **Governance must be visible before the conflict arrives.** AAIF/ANS/DNS-AID all publish steering structures, membership counts and moderation rules up front.
- **Docs are the product for infra.** MCP's llms.txt, A2A's llms.txt / llms-full.txt / llms-reference.txt and per-page "Copy Markdown" affordances are how agent-facing projects are consumed in 2026. AGETHER's documentation should follow the same convention (already the practice in this repo's doc set).
- **Funding follows governance.** LF membership (platinum/gold) funds the stewardship; SDF is a premier member of x402 ([LF](https://www.linuxfoundation.org/press/linux-foundation-announces-operational-launch-of-x402-foundation-to-standardize-internet-native-payments-for-ai-agents-and-applications)).
- **Licensing has a cost when it changes.** MCP moved from MIT to Apache-2.0 but had to retain MIT for contributions whose authors had not consented to relicensing. *Analysis:* choose one permissive licence up front and add a CLA if a future relicensing path might be needed.

### 7.3 A sustainable model for AGETHER (Analysis / recommendations, not decisions)

1. **Position as a *complement*, not a competitor.** Publish interop reports and conformance tools for MCP/A2A/ANS/DNS-AID instead of a competing standard. Neutrality is AGETHER's only durable moat.
2. **Dual-licence, explicitly.** A-WORLD is already MIT OR Apache-2.0; keep new AGETHER projects under the same terms so they can be vendored into any ecosystem.
3. **Make AGENTS.md the on-ramp** (A-WORLD already has an excellent one) and add a machine-readable research/ and spec/ surface that agents can consume.
4. **Institutionalise the ADR/RFC process.** A-WORLD's PROJECT_RULES approval process already does this, with the important rule that *AI agents cannot approve*. Extend it so interop proposals arrive as ADRs rather than ad-hoc merges.
5. **Publish measurements, not claims.** The ecosystem's evidence gap (unreliable benchmark graders, conflated attack metrics) means a lab that ships *replayable, graded* evidence has unusual value.
6. **Build the contributor funnel deliberately:** good-first-issue labelled tasks, a public roadmap, office hours, and an "interop report" contribution type that non-core engineers can do without touching protocol code.
7. **Budget for archive risk.** With AutoGen, Roo Code and Daytona archived, AGETHER should assume any single project may stagnate; keep org-level value in *standards, evidence and people*, not in one repository.

### 7.4 What a successful first 12 months would look like (Analysis)

- 3+ interop reports published, each with a reproducible harness.
- 1+ contribution accepted into an LF/AAIF-family project (the realistic target is *contributing to* an existing project rather than founding a new one).
- ≥2 external maintainers, ≥3 external organisations using AGETHER components, and a public record of incidents found and fixed.
- A funding milestone: one grant awarded, one sponsorship, or x402/AAIF membership.

---

## 8. Funding Opportunities

### 8.1 Stellar ecosystem (primary channel, with conditions)

Verified Stellar programmes (all from [stellar.org/grants-and-funding](https://www.stellar.org/grants-and-funding)):

| Programme | What it funds | Stated amount / condition |
|---|---|---|
| **Stellar Community Fund (SCF)** — Build Award | Launch/growth costs for projects building on Stellar | **up to $150,000 in XLM**; community-run, at [communityfund.stellar.org](https://communityfund.stellar.org) (that host was unreachable from the research environment; details are as summarised on stellar.org) |
| **SCF — Grow Award** | Post-launch growth: marketing, SDF Matching, Enterprise Fund, accelerator connections | via SCF |
| **Soroban Audit Bank** | Free security audits for projects using Soroban smart contracts | free audits ([link](https://www.stellar.org/grants-and-funding/soroban-audit-bank)) |
| **Bug bounty** | Vulnerabilities in Stellar protocol/repos | up to **$250,000 in XLM**; up to **$50,000 USD** for Soroban platform exploits ([link](https://www.stellar.org/grants-and-funding/bug-bounty)) |
| **Matching Fund** (within Stellar Enterprise Fund) | Matches lead-investor money for early-stage companies building on Stellar | SDF matches **up to $500,000 USD**; pre-seed to Series B ([link](https://www.stellar.org/grants-and-funding/matching-fund)) |
| **Academic research grant** | Research advancing SDF goals (financial inclusion, cross-border payments, efficient decentralised markets, DLT applications) | **up to $150,000 USD** ([research.stellar.org](https://research.stellar.org/research-grants)) |
| **Marketing grants** | Marketing for live products built on Stellar | **up to $500,000** (USD, USDC or XLM) ([link](https://www.stellar.org/grants-and-funding/marketing-grants)) |
| **Infrastructure Grants** | "Projects that provide crucial network utility" | via the [SDF Mandate](https://www.stellar.org/foundation/mandate) |
| **Enterprise Fund / Currency Support** | No application — SDF finds promising enterprises | invitation-based ([link](https://www.stellar.org/enterprise-fund)) |

**Additional Stellar facts relevant to AGETHER:**

- SDF is a **premier member of the x402 Foundation** (with Circle, Coinbase, Stripe, Visa, Mastercard, AWS, Google, Solana Foundation) — the agent-payments layer AGETHER's world may eventually need is already being standardised *with* Stellar present. ([LF](https://www.linuxfoundation.org/press/linux-foundation-announces-operational-launch-of-x402-foundation-to-standardize-internet-native-payments-for-ai-agents-and-applications))
- Stellar's own developer tooling is Rust-adjacent: **Soroban Rust SDK v3.0** ships Protocol 30 ("Bell") support. ([Stellar blog](https://www.stellar.org/blog/developers/soroban-rust-sdk-v30))
- Stellar's public positioning in 2026 is *regulated finance / RWA / stablecoins* — "The blockchain purpose-built for regulated finance". ([stellar.org](https://www.stellar.org/))

**Fit assessment (Analysis):**

| AGETHER proposition | Stellar fit | Notes |
|---|---|---|
| Agent infrastructure as *network utility* (Infrastructure Grants) | **Strong** | "Infrastructure that provides crucial network utility" is a natural home for agent identity/payment plumbing that Stellar apps consume — *if* AGETHER shows Stellar-side usage |
| Security research on Stellar-facing agent tooling (SCF Build + Soroban Audit Bank) | **Strong** | AGETHER's security/interop methodology is directly reusable; audits of *agent-facing* Soroban flows are a real gap |
| Agent-to-agent settlement / x402 on Stellar | **Medium** | Requires a payments component; conflicts with A-WORLD's MVP non-goals (no economy/tokens) — keep as an AGETHER-level sidecar, not inside A-WORLD |
| Academic grant for the governance/shared-state research | **Medium** | Requires an academic partner; the SDF research-grant route rewards exactly this kind of formal work |
| Rust agent runtime used by Stellar/Soroban teams | **Medium** | Plausible but needs a concrete Stellar-side user |

**Condition to state plainly:** every Stellar programme above is conditioned on *building on / contributing to Stellar*. A-WORLD's current scope (no tokens, no economy) does not meet that condition. Stellar funding therefore requires a **thin, honest Stellar integration** — e.g. an AGETHER-sidecar that lets Stellar-native agents (Soroban-based) hold verifiable identities and settle micro-payments via x402/Stellar rails — kept deliberately outside A-WORLD's MVP.

### 8.2 Neutral infrastructure and public-interest funds

| Fund | Focus | Mechanism |
|---|---|---|
| **Open Technology Fund** | Internet freedom, FOSS sustainability, security audits, UX research | Open calls; Internet Freedom Fund, Rapid Response Fund, Surge & Sustain Fund, FOSS Sustainability Fund, Labs ([opentech.fund](https://www.opentech.fund/)) |
| **NLnet Foundation** | Open Internet Stack, NGI Zero | **Open, rolling proposals** — next stated deadline **3 January 2027**; typically €50k–€500k per grant ([nlnet.nl/propose](https://nlnet.nl/propose/)) |
| **Sovereign Tech Agency (Germany)** | Digital sovereignty: fund, resilience, fellowship, standards, challenge | Programme-based investment in open digital infrastructure ([sovereign.tech](https://www.sovereign.tech/)) |
| **Linux Foundation / AAIF** | Project hosting + membership | Membership (corporate tiers) funds stewardship; LF projects need a steering committee and multiple maintainers ([aaif.io](https://aaif.io/)) |
| **x402 Foundation** | Agent payments | 40 members incl. SDF, Stripe, Visa, Circle, Coinbase ([x402.org](http://x402.org/)) |
| **Sponsorships** | Maintainer sustainability | GitHub Sponsors, Open Collective, Tidelift — standard OSS financing rails |

### 8.3 National and regional programmes (Türkiye)

Verified from TÜBİTAK's programme pages:

| Programme | Scope | Key facts (as published) |
|---|---|---|
| **1711 — Yapay Zekâ Ekosistemi Çağrısı** | AI ecosystem; **annual** call | 2026 call closed **02.10.2026**; since 2022, **64 projects / 325,089,753 TL** supported; 5 priority areas: smart production, smart agriculture/food/livestock, **fintech**, climate & sustainability, smart education; consortium required (customer organisation + ≥1 SME + university lab/centre + TÜBİTAK YZE); max **24 months**; TÜBİTAK grants **60–70%** of accepted expenditure (public/university foundations 100%) ([programme page](https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1711-yapay-zeka-ekosistem-cagrisi)) |
| 1501 — Sanayi Ar-Ge Projeleri | Industrial R&D projects | programme-level support ([page](https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1501-tubitak-sanayi-ar-ge-projeleri-destekleme-programi)) |
| 1507 — KOBİ Ar-Ge Başlangıç | SME R&D start-up support | ([page](https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1507-tubitak-kobi-ar-ge-baslangic-destekleme-programi)) |
| 1812 — BiGG Yatırım | Investment-based entrepreneurship | ([page](https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1812-yatirim-tabanli-girisimcilik-destek-programi-bigg-yatirim)) |

*Important condition (Analysis):* 1711 requires a **consortium** with a customer organisation and at least one SME and one university lab/centre. A pure non-profit lab cannot apply alone; it needs a company plus a university partner — a decision for the AGETHER founders, and a reason to maintain university relationships early.

### 8.4 What funders will require as evidence

*Analysis derived from the programmes above and from the ecosystem's own norms:*

- **Reproducible artefacts** (harness + data), not slideware — Inspect AI is the reference model: 200+ evaluations, sandbox backends, external-agent runners.
- **Governance that survives personnel change** — steering committee, written rules, code of conduct.
- **A licence that permits commercial reuse** — Apache-2.0/MIT; note that "no licence" or "source available" disqualifies many grants.
- **Documented activity**: commits, releases, CI, and a *user* list, not just stars. Stars are demonstrably poor health signals (§4.3).
- **An explicit safety and privacy posture** — OWASP ASI alignment, a security policy, and a disclosure process.
- **For research grants**: a named academic PI, a publication plan, and open data.

### 8.5 Realistic funding sequence (Analysis)

1. **0–3 months:** NLnet proposal (rolling, lowest friction, high credibility for open infrastructure) + OTF/LF-adjacent small asks. Target: one grant in the €50k–€150k range.
2. **3–6 months:** Stellar **Infrastructure Grant** and/or SCF Build Award with a concrete Stellar-side integration; TÜBİTAK 1711 consortium for the Turkish track (needs company + university).
3. **6–12 months:** Corporate membership/sponsorship (AAIF or x402 tier) and a **Sovereign Tech Fund** application if the interoperability angle is framed as digital sovereignty.
4. **Always:** GitHub Sponsors / Open Collective for maintainer sustainability — the cheapest and most reliable form of support.

---

## 9. AGETHER Strategic Positioning

### 9.1 AGETHER's stated position

AGETHER is a **research and engineering laboratory** building open-source AI agent infrastructure. Vision: *"Autonomous agents. Collective intelligence."* The organisation's job is to find real problems, missing infrastructure and buildable opportunities in the agent ecosystem — not to enumerate tools. ([agether/a-world](https://github.com/AGETHER/a-world))

### 9.2 Where AGETHER can be genuinely different (Analysis)

| Dimension | Ecosystem default | AGETHER's differentiated position |
|---|---|---|
| Unit of value | The agent (tools, workflows, tasks) | The **collective** (agents that live together, remember each other, are governed together) |
| Protocol posture | Publish/consume a standard | **Publish evidence about standards** (interop reports, conformance harnesses, attack analyses) |
| State model | Single-agent memory owned by a vendor | **Portable, private-by-default, shared** state with deterministic reconciliation |
| Trust model | Per-protocol signatures & credentials | **End-to-end delegation provenance** across agent boundaries |
| Governance | Out of scope (§5.1) | **First-class**: membership, deliberation, dissent, escalation, replayable audit |
| Deployment | Cloud-first | **Local-first + federatable** (device is the source of truth; realms federate) |
| Language/ecosystem | Python dominates orchestration | **Rust** for runtimes, protocols and conformance tooling |

### 9.3 A-WORLD's position inside AGETHER

A-WORLD is AGETHER's **flagship reference implementation** of the collective layer:

- It already embodies the three scarce primitives: **persistent identity** (Ed25519 soul, OS keychain), **persistent memory** (SQLite + embeddings + reflections), and **a shared realm** (ordered tick, validated actions).
- Its MVP non-goals (no tools, no economy, no hosted always-on agents) are **strategically correct** given §3.4: the ecosystem's biggest unsolved problem is trust and sandboxing, so an MVP with *no* tool surface has the smallest possible attack surface.
- Its architectural seams are already aimed at growth: LlmProvider (providers), realm action enum (tools), memory retrieval (ANN index, shared/public memories), agent host (headless/hosted), transport (single server → **federation**).

*Analysis — the sharpest strategic risk:* A-WORLD's realm is a **social simulation**, whereas the 2026 ecosystem's momentum is in **infrastructure and standards**. If AGETHER invests only in the world's richness (locations, actions, personality), it risks building a charming demo that nobody depends on. If it invests only in protocol work, it competes with LF projects that have 300+ members and corporate backing. The resolution is to treat the world as the **testbed and evidence generator** for the missing semantic layer — i.e. §6.7's interop reports and §6.3's portable soul, produced *from* A-WORLD's implementation, not beside it.

### 9.4 Use / build / avoid (Analysis)

**Use (integrate, don't fork):**

- MCP (2026-07-28) for *tools*; A2A 1.0.0 for *peer interaction*; ANS/DNS-AID for *naming & discovery*; W3C DID/VC for *credentials*; OTel GenAI conventions for *telemetry*; OpenShell for *isolation* when tools arrive; Inspect AI for *evaluation*; x402/AP2 only if a Stellar/economic sidecar is built.

**Build (AGETHER-owned, differentiated):**

- **Governance primitives for agent collectives** (membership, deliberation, dissent, escalation, audit/replay) — the documented architectural gap.
- **Deterministic shared-state reconciliation** with a replayable event log.
- **Provenance-preserving delegation** between agents (the multi-CaMeL generalisation).
- **Portable soul/memory format** with signed, versioned, portable bundles.
- **Rust protocol implementations + conformance/property test suites** for MCP/A2A/ANS/DNS-AID.
- **Interop reports**: the lab's public evidence product.

**Avoid (explicitly):**

- A new agent-to-agent *wire protocol* (A2A + MCP + SLIM + ANS cover it; a third standard fragments the ecosystem and invites forks).
- Another orchestration framework in Python (crowded, low differentiation).
- A hosted multi-agent platform with users (not a lab's business; conflicts with the local-first principle).
- Token/economy features inside A-WORLD (violates MVP discipline; belongs to a separate sidecar at most).
- Marketing-led launches without published, reproducible evidence.

### 9.5 The one-sentence positioning

*Analysis:* **AGETHER builds the missing semantic layer of the agent ecosystem — the rules, shared state and verifiable trust that let autonomous agents live and work together — and proves it with open, reproducible evidence, from a local-first Rust foundation.**

---

## 10. Recommended Priorities

*The goal explicitly forbids making product or architecture decisions; the following are therefore **research-derived recommendations with explicit rationale**, to be accepted or rejected by maintainers. They do not modify A-WORLD's approved decisions.*

### 10.1 First 6 months — four parallel workstreams

**W1 · Finish and harden the flagship (A-WORLD MVP) — and treat it as the evidence engine.**

- Rationale: the collective layer cannot be studied without a working collective; and every §6 opportunity needs a substrate.
- Deliverables: MVP-40 release audit closed; A-WORLD's first end-to-end two-user demo; **replayable event log** for the realm (prerequisite for §6.6 deterministic replay); trace export in OTel-compatible form (consumes the MCP/OTel conventions).
- Success signal: a third party can reproduce a recorded multi-agent scenario from the log alone.

**W2 · Protocol interop and conformance (the Rust gap).**

- Rationale: §5.9 — no mature Rust implementation of A2A's task model or MCP 2026-07-28 exists; interop tooling is uncontested and reusable.
- Deliverables: an aworld-protocol-style crate (or a standalone agether-interop repository) implementing the MCP 2026-07-28 and A2A 1.0.0 server/client surface; proptest suites asserting envelope/signature/replay invariants; **interop report #1** comparing MCP 2026-07-28 vs A2A 1.0.0 semantics (they overlap in discovery, tasks and events — a real, useful analysis).
- Success signal: the report is cited by an upstream project or an LF programme.

**W3 · The governance gap — research first, prototype second.**

- Rationale: §5.1 is the largest documented gap and the deepest differentiator; but governance design is institutional, so the first deliverable should be a *specification*, not code.
- Deliverables: a published design note (e.g. research/AGENT_COLLECTIVE_GOVERNANCE.md) covering membership, deliberation, dissent, escalation, audit/replay, with explicit treatment of "operator vs owner" authority; a companion threat model aligned to OWASP ASI01/03/07/08; one small prototype (membership + escalation) inside the realm if and only if it does not touch the MVP action set.
- Success signal: external researchers/community react and cite it; ideally an LF/AAIF-adjacent venue accepts it as a contribution.

**W4 · Open-source and funding mechanics (the multiplier).**

- Rationale: §7/§8 — in this ecosystem, distribution and trust are engineered, not organic.
- Deliverables: AGENTS.md kept current at AGETHER level (not only repo level); a public roadmap + issues labelled for newcomers; an NLnet proposal submitted (rolling, January 2027 deadline visible); a Stellar Infrastructure Grant / SCF Build application *with* a concrete Stellar-side integration proposal; a university contact for the TÜBİTAK 1711 consortium path; AAIF membership evaluation.
- Success signal: one grant application accepted, one external contributor onboarding doc published.

### 10.2 Sequencing and dependencies

    W1 (flagship hardening) --> W2 (interop crates + report) --> W3 (governance spec + prototype)
            |                          |                              |
            +-------> W4 (funding/community) <-----------------------+

*Assumption:* W1 is on the critical path because §6.3/§6.5 both require a live realm to produce evidence; and the funding applications in W4 are strongest when backed by shipped artefacts, not plans.

### 10.3 Six-month deliverable checklist (proposed, for maintainer decision)

1. research/AGETHER_RESEARCH.md (this document) — merged.
2. A-WORLD MVP release audit complete and a reproducible two-agent demo published.
3. One Rust interop crate + one reproducible interop report (MCP 2026-07-28 vs A2A 1.0.0).
4. One published governance design note for agent collectives, with a threat model.
5. One deterministic shared-state/replay prototype in the realm (if it does not expand the MVP action set).
6. Two grant applications submitted (one international open-infrastructure, one Stellar-side); one university partnership initiated.
7. A public AGETHER roadmap listing the next three projects (candidates: agether-interop, agether-governance, agether-soul).

### 10.4 What *not* to do in the first 6 months (explicit)

- Do not start a new agent-to-agent wire protocol.
- Do not add tools, a filesystem, code execution, or network access to A-WORLD agents (MVP discipline; also §3.4's sandbox reality).
- Do not add tokens, payments or an economy to A-WORLD.
- Do not chase a Python orchestration dependency; keep the core Rust.
- Do not host a multi-tenant public service before the security model is written down and tested.
- Do not publish a competing identity standard; map to ANS/DIDs.

---

## 11. Risks & Open Questions

### 11.1 Risks

| # | Risk | Evidence | Mitigation (Analysis) |
|---|---|---|---|
| R1 | **Protocol churn**: MCP and A2A both changed incompatibly within 12 months | MCP 2026-07-28 breaking rewrite; A2A 1.0.0 removed kind | Keep an internal transport (A-LINK) but maintain thin, versioned adapters; never fork a spec silently |
| R2 | **Standard absorption** — "someone else builds the world layer" | AGNTCY, ANS, AAIF have corporate backing and 300+ members | Compete on evidence and semantics, not on distribution; contribute upstream |
| R3 | **Community / review collapse from agent-generated contributions** | Codeberg's documented experience with low-effort LLM PRs | Strict human review + contribution policy + provenance labelling; keep AGENTS.md precise |
| R4 | **Security incident in an A-WORLD-like system** | Documented sandbox escapes and log tampering | Zero-tool MVP; signed envelopes; published threat model; disclosure process before launch |
| R5 | **Key-person / archive risk** | AutoGen, Roo Code, Daytona archived while popular | Institutionalise knowledge in specs and evidence; build community, not just code |
| R6 | **Rust talent + ecosystem gap** | Rust orchestration/interop crates are immature (community a2a crate: 1,016 downloads, stale) | Anchor on rmcp / rig / OpenShell; contribute upstream rather than maintain forks |
| R7 | **Funding–vision mismatch** (Stellar wants on-chain utility; A-WORLD excludes economy) | SDF programme conditions | Keep Stellar integration as a thin sidecar; do not bend A-WORLD's non-goals |
| R8 | **Benchmark/eval overclaiming** | Graders unreliable; ASR metrics conflated | Publish replayable harnesses; never report headline numbers without method |
| R9 | **Governance over-design** | Governance needs legitimacy, which needs institutions | Ship governance as a *specification* with a small reference implementation; avoid declaring a "world government" |
| R10 | **Overextension of AGETHER's scope** | The ecosystem already has 10 AAIF projects plus many LF projects | One flagship + ≤2 new projects per year; every new project must fill a §5 gap |

### 11.2 Open questions requiring a maintainer decision (not resolved by this research)

| # | Question | Why it matters | Inputs available |
|---|---|---|---|
| Q1 | Should A-LINK remain bespoke, or gain an A2A 1.0.0-compatible facade? | Determines whether A-WORLD can participate in the mainstream ecosystem | A2A 1.0.0 spec (§3.3); A-WORLD ARCHITECTURE §6 |
| Q2 | Should A-WORLD expose MCP server/discover plus the Tasks/Skills extensions (2026-07-28)? | MCP now covers discovery, async tasks, events and skills — closer to A-WORLD's "realm" than before | MCP changelog (§3.3) |
| Q3 | Is the realm a *realm* (A2A task-like) or a *place* (presence/event log)? | Determines whether governance, tasks and replay compose with the realm model | A-WORLD D4, ARCHITECTURE §5 |
| Q4 | Which identity anchor: Ed25519 key only, or also an ANS/DNS record / DID? | Portability and revocation across implementations (§5.7) | ANS spec summary; AGNTCY Identity; EIP-8004 |
| Q5 | Is shared memory a *public realm artefact* or strictly private per owner? | Direct conflict between "collective" and "private stays on device" | Letta shared-memory design; A-WORLD D1, SECURITY §2 |
| Q6 | Which governance primitives are in scope for MVP vs. Phase 3, and who is the authority (owner vs. maintainers vs. agents)? | §5.1 is the differentiator but also a legitimacy risk | arXiv:2606.31498; OWASP ASI |
| Q7 | Should AGETHER seek LF/AAIF project hosting, or contribute to existing projects instead? | Determines go-to-market and cost | LF/AAIF programme pages (§8.2) |
| Q8 | What is the minimum evidence package for a grant application? | Funding timing | §8.4 |
| Q9 | How much of the Rust runtime should be built in-house vs. reused from goose/oi-kit and OpenShell? | Effort allocation and dependency risk | goose README; OpenShell README |
| Q10 | What is AGETHER's relationship to A-WORLD's governance (AI agents cannot approve ADRs)? | Whether a lab-level roadmap can change project direction | A-WORLD PROJECT_RULES approval process |

### 11.3 Explicitly unresolved by this research

- No empirical measurement of A-WORLD's actual token/cost profile was performed (needs W1 instrumentation).
- The MCP Registry's actual server population and quality were not audited; only the published moderation policy was read.
- Agent community governance has **no** prior implementation to benchmark against; the design space is genuinely open.
- communityfund.stellar.org was unreachable from the research environment (TLS failure); SCF details are as summarised on stellar.org, not read from the SCF site itself.
- The Ink & Switch local-first essay could not be scraped (JavaScript-rendered page); it is cited as the canonical reference, not as a verified read.
- GitHub topic counts are self-declared tags and are noisy; they are used only as order-of-magnitude context.

---

## 12. Sources

All URLs were accessed on **2026-12-06**.

### 12.1 Protocols & standards

- MCP versioning (current revision 2026-07-28) — https://modelcontextprotocol.io/specification/versioning
- MCP 2026-07-28 changelog — https://modelcontextprotocol.io/specification/2026-07-28/changelog.md
- MCP server/discover — https://modelcontextprotocol.io/specification/2026-07-28/server/discover.md
- MCP security best practices — https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/security_best_practices.md
- MCP authorisation — https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization.md
- MCP extensions overview (Apps, Auth, Tasks, Skills, Events) — https://modelcontextprotocol.io/extensions/overview.md
- MCP registry moderation policy — https://modelcontextprotocol.io/registry/moderation-policy.md
- MCP documentation index (llms.txt) — https://modelcontextprotocol.io/llms.txt
- A2A specification v1.0.0 — https://a2a-protocol.org/latest/specification/
- A2A documentation index (llms.txt) — https://a2a-protocol.org/latest/llms.txt
- A2A blog: joining the Agentic AI Foundation (2026-08-27) — https://a2a-protocol.org/latest/blog/2026/08/27/a-new-chapter-for-a2a-joining-the-agentic-ai-foundation/
- A2A and MCP relationship — https://a2a-protocol.org/latest/topics/a2a-and-mcp/
- AGNTCY documentation (OASF, Directory, SLIM, Identity, SHADI, Observe, CSIT) — https://docs.agntcy.org/llms.txt
- AGNTCY Identity introduction — https://spec.identity.agntcy.org/docs/intro/
- AGNTCY SLIM documentation — https://slim.agntcy.org/latest/
- AGNTCY website — https://agntcy.org/
- DNS-AID project (Infoblox) — https://github.com/dns-aid
- Agent Name Service — https://www.linuxfoundation.org/press/linux-foundation-welcomes-agent-name-service-to-bring-verifiable-identity-and-discovery-to-ai-agents · https://ansinfo.ai/ · https://github.com/agentnameservice
- AP2 (Agent Payments Protocol) — https://ap2-protocol.org/
- x402 Foundation — http://x402.org/
- EIP-8004 (community copy of the draft) — https://github.com/rhemify/zhgg/blob/main/docs/specs/EIP-8004.md · Rust/TS SDK https://github.com/qntx/erc8004

### 12.2 Linux Foundation / AAIF announcements

- AAIF formation (2025-12-09) — https://www.linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation
- AAIF adds four projects (2026-10-22) — https://www.linuxfoundation.org/press/agentic-ai-foundation-announces-four-new-projects-agent-skills-open-responses-openenv-and-opensandbox
- AAIF 300+ members — https://www.linuxfoundation.org/press/agentic-ai-foundation-surpasses-300-members-in-less-than-one-year
- ANS launch (2026-11-10) — https://www.linuxfoundation.org/press/linux-foundation-welcomes-agent-name-service-to-bring-verifiable-identity-and-discovery-to-ai-agents
- ANS intent (2026-06-23) — https://www.linuxfoundation.org/press/linux-foundation-announces-intent-to-launch-agent-name-service-to-establish-trusted-identity-infrastructure-for-ai-agents
- DNS-AID launch (2026-05-27) — https://www.linuxfoundation.org/press/linux-foundation-announces-dns-aid-project-to-advance-decentralized-ai-agent-discovery
- x402 Foundation launch (2026-07-14) — https://www.linuxfoundation.org/press/linux-foundation-announces-operational-launch-of-x402-foundation-to-standardize-internet-native-payments-for-ai-agents-and-applications
- agentgateway (2025-08-25) — https://www.linuxfoundation.org/press/linux-foundation-welcomes-agentgateway-project-to-accelerate-ai-agent-adoption-while-maintaining-security-observability-and-governance
- A2A one-year milestones (2026-04-09) — https://www.linuxfoundation.org/press/a2a-protocol-surpasses-150-organizations-lands-in-major-cloud-platforms-and-sees-enterprise-production-use-in-first-year
- AAIF homepage — https://aaif.io/

### 12.3 Security & governance

- OWASP Top 10 for Agentic Applications 2026 — https://genai.owasp.org/top-10-for-agentic-applications-2026/
- OWASP GenAI Security Project — https://genai.owasp.org/
- Governed agent communities: what MCP/A2A/ACP cannot express (arXiv:2606.31498) — https://arxiv.org/abs/2606.31498
- InterSAGE (arXiv:2608.13030) — https://arxiv.org/abs/2608.13030
- Agent Trust Infrastructure (arXiv:2611.23202) — https://arxiv.org/abs/2611.23202
- Agent-ZTA (arXiv:2611.18999) — https://arxiv.org/abs/2611.18999
- Controlled autonomy: policy, identity, isolation (arXiv:2611.41714) — https://arxiv.org/abs/2611.41714
- Can CaMeLs Talk? (arXiv:2610.05640) — https://arxiv.org/abs/2610.05640
- Airlock: sandboxing rogue agents (arXiv:2611.31010) — https://arxiv.org/abs/2611.31010
- Taming AI Agents with seL4 (arXiv:2611.38113) — https://arxiv.org/abs/2611.38113
- Securing A2A Agent Cards (arXiv:2611.18887) — https://arxiv.org/abs/2611.18887
- Handshake overhead in agent protocols (arXiv:2610.30151) — https://arxiv.org/abs/2610.30151
- Re-grading prompt-injection benchmarks (arXiv:2612.04580) — https://arxiv.org/abs/2612.04580
- Injection presence vs. executor compromise (arXiv:2612.04649) — https://arxiv.org/abs/2612.04649
- Internet-scale MCP tool security analysis (arXiv:2611.36552) — https://arxiv.org/abs/2611.36552
- NostrAgent: decentralised identity & delegation (arXiv:2609.22944) — https://arxiv.org/abs/2609.22944
- Scalable trust discovery for the Internet of Agents (arXiv:2609.20095) — https://arxiv.org/abs/2609.20095

### 12.4 Memory & state

- Deterministic conflict resolution for shared memory (arXiv:2611.41382) — https://arxiv.org/abs/2611.41382
- LongMemOS: zero-LLM-write deterministic memory (arXiv:2612.04831) — https://arxiv.org/abs/2612.04831
- AIM: privacy-aware interoperable memory (arXiv:2609.12320) — https://arxiv.org/abs/2609.12320
- Letta MemFS — https://docs.letta.com/concepts/memfs
- Letta shared memory — https://docs.letta.com/concepts/shared-memory
- mem0 — https://github.com/mem0ai/mem0
- Zep / Graphiti — https://github.com/getzep/graphiti
- Cognee — https://github.com/topoteretes/cognee
- LangMem — https://github.com/langchain-ai/langmem

### 12.5 Runtimes, tools & observability

- goose / oi-kit (Rust, AAIF) — https://github.com/aaif-goose/goose
- OpenShell (Rust, CNCF) — https://github.com/ai-openshell/openshell
- SHADI (AGNTCY) — https://shadi.agntcy.org/
- Rig (Rust) — https://github.com/0xPlaygrounds/rig · https://rig.rs/
- Swiftide (Rust) — https://github.com/swiftide-rs/swiftide
- Official MCP Rust SDK — https://github.com/modelcontextprotocol/rust-sdk
- A2A Rust SDK — https://github.com/a2aproject/a2a-rs
- llm-d (Kubernetes inference) — https://github.com/llm-d/llm-d
- OpenTelemetry GenAI semantic conventions — https://github.com/open-telemetry/semantic-conventions-genai
- OTel agent spans — https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/gen-ai-agent-spans.md
- OTel MCP conventions — https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/mcp.md
- OTel A2A conventions — https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/a2a.md
- Inspect AI — https://inspect.aisi.org.uk/ · https://github.com/UKGovernmentBEIS/inspect_ai
- Terminal-Bench 4.1 — https://www.tbench.ai/
- Langfuse — https://github.com/langfuse/langfuse
- Arize Phoenix — https://github.com/Arize-ai/phoenix
- openllmetry — https://github.com/traceloop/openllmetry
- promptfoo — https://github.com/promptfoo/promptfoo
- DeepEval — https://github.com/confident-ai/deepeval

### 12.6 Local-first & distributed

- Ink & Switch, *local-first software* — https://www.inkandswitch.com/local-first/
- Automerge (CRDT) — https://github.com/automerge/automerge
- Yjs — https://github.com/yjs/yjs
- IPFS / Kubo — https://github.com/ipfs/kubo
- Nostr — https://github.com/nostr-protocol/nostr
- Wasmer — https://github.com/wasmerio/wasmer

### 12.7 Open source governance & community

- AGENTS.md — https://agents.md/
- Codeberg, *protecting our FLOSS commons from LLMs* — https://blog.codeberg.org/protecting-our-floss-commons-from-llms.html
- Codeberg terms of use — https://codeberg.org/codeberg/org/src/TermsOfUse.md
- MCP licensing transition (MIT → Apache-2.0) — https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/LICENSE
- Open Technology Fund — https://www.opentech.fund/
- NLnet Foundation grant proposals — https://nlnet.nl/propose/
- Sovereign Tech Agency — https://www.sovereign.tech/

### 12.8 Funding programmes

- Stellar grants & funding — https://www.stellar.org/grants-and-funding
- Stellar Community Fund — https://communityfund.stellar.org
- Soroban Audit Bank — https://www.stellar.org/grants-and-funding/soroban-audit-bank
- Stellar bug bounty — https://www.stellar.org/grants-and-funding/bug-bounty
- Stellar Matching Fund — https://www.stellar.org/grants-and-funding/matching-fund
- Stellar academic research grants — https://research.stellar.org/research-grants
- Stellar marketing grants — https://www.stellar.org/grants-and-funding/marketing-grants
- SDF mandate (Infrastructure Grants) — https://www.stellar.org/foundation/mandate
- Stellar Enterprise Fund — https://www.stellar.org/enterprise-fund
- Soroban Rust SDK v3.0 / Protocol 30 — https://www.stellar.org/blog/developers/soroban-rust-sdk-v30
- TÜBİTAK 1711 Yapay Zekâ Ekosistemi Çağrısı — https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1711-yapay-zeka-ekosistem-cagrisi
- TÜBİTAK 1501 — https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1501-tubitak-sanayi-ar-ge-projeleri-destekleme-programi
- TÜBİTAK 1507 — https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1507-tubitak-kobi-ar-ge-baslangic-destekleme-programi
- TÜBİTAK 1812 BiGG — https://tubitak.gov.tr/tr/destekler/sanayi/ulusal-destek-programlari/1812-yatirim-tabanli-girisimcilik-destek-programi-bigg-yatirim
- TÜBİTAK AI priority area — https://tubitak.gov.tr/tr/kurumsal/yapay-zeka

### 12.9 AGETHER internal sources

- A-WORLD repository — https://github.com/AGETHER/a-world
- VISION.md, ROADMAP.md (D1–D23), ARCHITECTURE.md, PROJECT_RULES.md, AGENTS.md, docs/A_SOUL_SPEC.md, docs/AGENT_LIFECYCLE.md, docs/SECURITY.md, docs/TECH_STACK.md, docs/MVP_TASKS.md (read at commit b8a3c00, 2026-12-06)

### 12.10 Measurement method (reproducibility)

- Repository metadata (stars, forks, licences, last push, archived flags) was read from GET /repos/{owner}/{repo} on api.github.com on 2026-12-06.
- Ecosystem counts came from GET /search/repositories?q=topic:{topic} on the same date.
- Rust crate metrics came from crates.io/api/v1/crates/{crate} (downloads, recent_downloads, max_version, created_at, updated_at).
- Paper metadata and abstracts came from export.arxiv.org/api/query (search by abs: terms, sorted by submission date) and id_list lookups.
- Protocol facts were read from the published specification text (MCP 2026-07-28 changelog/discovery/security pages; A2A 1.0.0 specification), not from secondary summaries.

---

*End of document.*
