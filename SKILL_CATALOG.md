# Master Brain catalog A-J

The 305 rows in seeds/catalog.json are target coverage, not imported third-party skills. The 15 original baseline entries in seeds/core-v1.json have actual authored guidance, but must pass owner acceptance and tests before active use. Catalog source mappings are candidate leads, not evidence that every topic has a matching upstream SKILL.md. Sources checked 2026-11-30 at repository/specification landing-page level where marked; commit and license fields intentionally null until audit. Do not fabricate license, versions, exact paths or download status.

## A. UI/UX & frontend (30 topics)
Sources: uiux, anthropic, vercel.

- ui-ux.design-brief
- ui-ux.visual-hierarchy — original starter
- ui-ux.typography
- ui-ux.color-system
- ui-ux.spacing-grid
- ui-ux.layout-composition
- ui-ux.responsive-design
- ui-ux.design-tokens — original starter
- ui-ux.component-system
- ui-ux.interaction-states
- ui-ux.loading-states
- ui-ux.empty-states
- ui-ux.error-states
- ui-ux.forms-usability
- ui-ux.dashboard-design
- ui-ux.data-visualization
- ui-ux.table-design
- ui-ux.navigation-patterns
- ui-ux.accessibility — original starter
- ui-ux.keyboard-navigation
- ui-ux.contrast
- ui-ux.focus-management
- ui-ux.mobile-first
- ui-ux.design-audit
- ui-ux.frontend-design
- ui-ux.react-rendering
- ui-ux.web-performance
- ui-ux.visual-regression
- ui-ux.flutter-ui
- ui-ux.design-handoff

## B. Architecture & code patterns (45 topics)
Sources: wshobson, solid, original.

- architecture.clean-architecture — original starter
- architecture.hexagonal-architecture
- architecture.layered-architecture
- architecture.modular-monolith — original starter
- architecture.domain-driven-design
- architecture.aggregate
- architecture.value-object
- architecture.domain-event
- architecture.dependency-inversion
- architecture.single-responsibility
- architecture.open-closed
- architecture.liskov-substitution
- architecture.interface-segregation
- architecture.composition-over-inheritance
- architecture.dependency-injection
- architecture.repository-pattern
- architecture.unit-of-work
- architecture.service-layer
- architecture.factory-method
- architecture.abstract-factory
- architecture.builder
- architecture.strategy
- architecture.adapter
- architecture.facade
- architecture.decorator
- architecture.proxy
- architecture.observer
- architecture.command
- architecture.state
- architecture.template-method
- architecture.chain-of-responsibility
- architecture.mediator
- architecture.iterator
- architecture.visitor
- architecture.bridge
- architecture.composite
- architecture.flyweight
- architecture.memento
- architecture.prototype
- architecture.singleton-tradeoffs
- architecture.cqrs
- architecture.outbox-pattern
- architecture.api-contracts
- architecture.refactoring
- architecture.architecture-review

## C. Development workflow (20 topics)
Sources: superpowers, original.

- workflow.brainstorming
- workflow.requirements-clarification
- workflow.implementation-planning
- workflow.vertical-slicing
- workflow.test-driven-development
- workflow.systematic-debugging — original starter
- workflow.root-cause-analysis
- workflow.verification-before-completion — original starter
- workflow.code-review
- workflow.review-feedback
- workflow.git-worktree
- workflow.git-branching
- workflow.commit-hygiene
- workflow.merge-conflict-resolution
- workflow.subagent-delegation
- workflow.parallel-development
- workflow.scope-control
- workflow.dependency-review
- workflow.release-checklist
- workflow.session-handover

## D. Language & framework (60 topics)
Sources: rust-skills, laravel, vercel, wshobson, official-docs.

- language.rust-ownership
- language.rust-lifetimes
- language.rust-error-handling — original starter
- language.rust-async
- language.rust-concurrency
- language.rust-traits
- language.rust-testing
- language.rust-profiling
- language.rust-crate-selection
- language.rust-ffi
- language.typescript-strictness
- language.typescript-generics
- language.typescript-discriminated-unions
- language.typescript-runtime-validation
- language.node-event-loop
- language.node-streams
- language.node-async-errors
- language.node-worker-threads
- language.nest-modules
- language.nest-dependency-injection
- language.nest-guards
- language.nest-interceptors
- language.nest-pipes
- language.nest-testing
- language.laravel-eloquent
- language.laravel-controllers
- language.laravel-validation
- language.laravel-policies
- language.laravel-queues
- language.laravel-transactions
- language.laravel-testing
- language.laravel-boost
- language.go-interfaces
- language.go-context
- language.go-goroutines
- language.go-channels
- language.go-errors
- language.go-testing
- language.react-hooks
- language.react-state
- language.react-component-composition
- language.react-effects
- language.react-query
- language.next-rendering
- language.next-caching
- language.next-server-components
- language.next-routing
- language.flutter-widgets
- language.flutter-state
- language.flutter-navigation
- language.flutter-performance
- language.dart-async
- language.python-typing
- language.python-async
- language.fastapi-contracts
- language.fastapi-testing
- language.cpp-raii
- language.cpp-memory-safety
- language.c-memory-management
- language.zig-allocator-basics

## E. Database & data engineering (25 topics)
Sources: supabase, wshobson, official-docs.

- database.schema-design
- database.normalization
- database.denormalization
- database.foreign-keys
- database.unique-constraints
- database.postgres-indexes
- database.postgres-explain
- database.postgres-locking
- database.postgres-rls
- database.mysql-indexes
- database.mysql-explain
- database.sqlite-wal
- database.sqlite-fts5
- database.sqlite-transactions
- database.sqlite-backup
- database.sql-injection-prevention
- database.sql-query-optimization
- database.n-plus-one
- database.transaction-isolation
- database.optimistic-concurrency — original starter
- database.safe-migration
- database.redis-caching
- database.cache-invalidation
- database.data-integrity
- database.backup-restore

## F. Security engineering (30 topics)
Sources: trailofbits, openai, official-docs.

- security.threat-modeling
- security.owasp-top-ten
- security.authentication
- security.authorization
- security.rbac
- security.tenant-isolation — original starter
- security.jwt-security
- security.cookie-security
- security.csrf
- security.xss
- security.ssrf
- security.sql-injection
- security.command-injection
- security.path-traversal
- security.upload-validation
- security.rate-limiting
- security.secret-management
- security.credential-rotation
- security.dependency-audit
- security.supply-chain-security
- security.secure-logging
- security.cryptography-selection
- security.session-management
- security.api-security
- security.desktop-loopback-security
- security.memory-safety
- security.static-analysis
- security.prompt-injection — original starter
- security.memory-poisoning
- security.incident-response

## G. Testing & QA (25 topics)
Sources: superpowers, trailofbits, anthropic, original.

- testing.unit-testing
- testing.integration-testing
- testing.end-to-end-testing
- testing.contract-testing
- testing.property-testing — original starter
- testing.fuzz-testing
- testing.mutation-testing
- testing.regression-testing
- testing.load-testing
- testing.stress-testing
- testing.soak-testing
- testing.benchmarking
- testing.visual-testing
- testing.accessibility-testing
- testing.component-testing
- testing.database-testing
- testing.concurrency-testing
- testing.fault-injection
- testing.crash-recovery
- testing.fixture-design
- testing.test-isolation
- testing.test-doubles
- testing.test-coverage
- testing.acceptance-testing
- testing.security-regression

## H. DevOps & infrastructure (30 topics)
Sources: wshobson, official-docs.

- devops.docker-multi-stage
- devops.docker-compose
- devops.container-security
- devops.kubernetes-deployments
- devops.kubernetes-services
- devops.kubernetes-resources
- devops.linux-permissions
- devops.linux-systemd
- devops.linux-processes
- devops.windows-task-scheduler
- devops.windows-packaging
- devops.github-actions
- devops.ci-quality-gates
- devops.release-automation
- devops.dns
- devops.http-networking
- devops.tcp-basics
- devops.reverse-proxy
- devops.tls
- devops.cloudflare-tunnel
- devops.cloudflare-dns
- devops.object-storage
- devops.structured-logging
- devops.metrics
- devops.tracing
- devops.health-checks
- devops.rollback-deployment
- devops.blue-green-deployment
- devops.resource-budgeting
- devops.disaster-recovery

## I. AI & agent engineering (25 topics)
Sources: agent-spec, huggingface, anthropic, original.

- ai.prompt-design
- ai.structured-output
- ai.context-engineering
- ai.context-budgeting — original starter
- ai.context-compaction
- ai.mcp-tools
- ai.mcp-transport
- ai.agent-loop
- ai.agent-orchestration
- ai.multi-agent-handoff
- ai.rag
- ai.graph-rag
- ai.embedding-selection
- ai.vector-similarity
- ai.hybrid-retrieval
- ai.reranking
- ai.model-routing
- ai.llm-evaluation
- ai.tool-evaluation
- ai.agent-reliability
- ai.memory-consolidation
- ai.skill-routing — original starter
- ai.skill-evaluation
- ai.local-inference
- ai.ai-safety

## J. Product & documentation (15 topics)
Sources: original, anthropic, openai.

- product.requirements-engineering
- product.prd-writing
- product.system-design
- product.technical-documentation
- product.openapi
- product.adr-writing
- product.mermaid-diagrams
- product.roadmap-planning
- product.dependency-planning
- product.acceptance-criteria — original starter
- product.definition-of-done
- product.technical-debt
- product.user-stories
- product.risk-register
- product.developer-handoff

## Source registry
- superpowers: https://github.com/obra/superpowers — Workflow, planning, debugging, TDD, review, worktrees; verified repository landing page
- anthropic: https://github.com/anthropics/skills — Frontend design, webapp testing, skill authoring; per-skill terms vary; verified repository landing page
- openai: https://github.com/openai/skills — Codex skill catalog; verify exact skill paths; verified repository landing page
- vercel: https://github.com/vercel-labs/agent-skills — React and web guidelines; verified repository landing page
- uiux: https://github.com/nextlevelbuilder/ui-ux-pro-max-skill — Design intelligence; data and scripts require separate audit; verified repository landing page
- wshobson: https://github.com/wshobson/agents — Broad software engineering patterns and workflow; verified repository landing page
- trailofbits: https://github.com/trailofbits/skills — Security, vulnerability analysis, testing; verified repository landing page
- supabase: https://github.com/supabase/agent-skills — PostgreSQL and Supabase engineering; verified repository landing page
- rust-skills: https://github.com/rewrite-rs/skills — Idiomatic Rust; verified repository landing page
- solid: https://github.com/ramziddin/solid-skills — SOLID, architecture, TDD; verified repository landing page
- huggingface: https://github.com/huggingface/skills — AI/ML workflows; verified repository landing page
- laravel: https://github.com/laravel/boost — Version-aware Laravel guidelines and skills; Laravel official docs and upstream skill page checked
- agent-spec: https://agentskills.io/specification — SKILL.md interoperability, not a domain skill; verified specification page
- official-docs: https://doc.rust-lang.org/book/ — Official technology documentation; see source manifest; reference targets; review each
- original: local authored pack — LKE-authored seed skill; not copied upstream; original project-authored material
Additional earlier candidate https://github.com/mulosbron/software-architecture-skills could not be opened in this review; do not include in automatic sourcing or claim verified. Verify availability independently if useful.

Official reference targets (not vendored content): https://doc.rust-lang.org/book/ ; https://rust-lang.github.io/api-guidelines/ ; https://go.dev/doc/effective_go ; https://www.typescriptlang.org/docs/ ; https://nodejs.org/en/learn ; https://docs.nestjs.com/ ; https://laravel.com/docs ; https://react.dev/learn ; https://nextjs.org/docs ; https://docs.flutter.dev/ ; https://docs.python.org/3/ ; https://fastapi.tiangolo.com/ ; https://www.sqlite.org/docs.html ; https://www.postgresql.org/docs/ ; https://dev.mysql.com/doc/ ; https://redis.io/docs/ ; https://owasp.org/www-project-top-ten/ ; https://www.w3.org/WAI/standards-guidelines/wcag/ ; https://docs.docker.com/ ; https://kubernetes.io/docs/ ; https://docs.github.com/actions ; https://developers.cloudflare.com/ ; https://modelcontextprotocol.io/specification/ . Resolve version to actual project and review terms; references are not claims of current API compatibility.

## Curation order
Wave 0: 15 original baseline entries; review, activate offline and test. Wave 1: audit specific UI/UX, workflow, architecture, Rust, testing and security candidates; target 30-50 active high-quality skills only after review. Wave 2: framework/database/infra packs targeted to actual projects, prefer official version-aware guidance (e.g. Laravel Boost). Wave 3: fill remaining target coverage as usefulness demonstrated; not mandatory to activate all 305. Each source must have exact immutable revision, file path, license/NOTICE, hash, trust, review, compatibility and evaluation. Prefer metadata-only link if reuse terms unclear; no scripts in core. Do not add external dependency merely to fulfill a planned topic.
