# Master project and idea playbook

When I say **“Read MasterSkill.md and apply it to [project or idea]”**, use this file as the routing guide. Inspect the project and the request, select only the workflows that fit, and carry useful decisions into the project. This file is an explicit playbook: agents should read it when I name it. It is not itself an automatically discovered `SKILL.md` package.

## Working rules

- Start with the requested outcome and the current project state. Keep the user's chosen scope, stack, and constraints.
- Classify the work as a business idea, a new software/product, a design task, or work in an existing project. A task can use more than one lane.
- Use skill descriptions to find relevant workflows. Load only the specific instructions needed for this task; do not load or run every skill by default.
- Reuse available skills when they fit. If an integration, CLI, login, API key, or plugin is unavailable, say so and continue with a reasonable manual path when possible.
- Keep proposals, decisions, and implementation separate. Do not claim simulated research is real customer evidence.
- Parallelize independent research and reviews. Keep one agent responsible for synthesis, and do not let multiple agents edit the same files at once.
- Do not silently install tools, route traffic through a provider, use paid APIs, enable cloud memory, access a logged-in account, or change external services. Explain the needed action and get my authorization first.
- Keep the personal skill library intact. Copy or link selected workflows into a project only when the project or its team should retain them.

## Step 1: orient to the request

Summarize the goal, users, platform, constraints, unknowns, and what would count as a useful first result. For an existing repository, inspect its README, structure, working tree, current conventions, and relevant code before planning changes. Do not create files just because this playbook names possible artifacts.

If a missing answer would materially change the design or implementation, ask a concise clarifying question. Otherwise state a reasonable assumption and proceed.

## Lane A: business or venture idea

Use Founder Skill when the request is to validate or plan a business. Its component skills are installed under the `founder-*` names. Keep their dependency order:

1. Use `founder-board` to frame the problem, assumptions, and decision to investigate.
2. Research competitors with `founder-competitors` and likely buyers with `founder-consumer` in parallel when their questions are independent. Treat the panel as simulated scenarios, not evidence of actual willingness to pay. Validate important conclusions with real people.
3. Use `founder-offer` after the research, then `founder-pricing` after buyer and competitor evidence is available.
4. Use `founder-cfo` with the proposed offer and price to examine costs, margin, and viability. Use `founder-ops` to identify how delivery works and feed operating costs back into the economics.
5. Use `founder-brand` if naming or brand position is in scope. Use `founder-marketing` once the audience, offer, and objections are understood.
6. Use `founder-plan` to compile the preceding outputs. Use `founder-launch` for a dated plan that starts with a small real-world demand test.

Do not run a large simulated panel by default. Choose the smallest useful research mode, preserve assumptions, and label unsupported claims.

## Lane B: new software or product

### Product definition and planning

For a meaningful new product or feature, define the user, problem, primary jobs, success measure, scope, and open decisions before coding. Use the installed `idea-refine` or `planning-and-task-breakdown` from addyosmani/agent-skills when the idea needs shaping or a clear brief needs task breakdown. For substantial technical or behavioral choices, use Elephant-Goldfish Model only on a supported, configured host; it is a plugin workflow, not a portable skill folder. Skip heavyweight spec review for small, obvious changes.

### Design the product

When I ask for product/UI design:

1. Identify target users, context, platform, core task, content, accessibility needs, responsive states, and brand constraints.
2. Inspect any existing app, design tokens, components, screenshots, and product rules before inventing a visual direction.
3. If the project has no design system, browse the [Awesome DESIGN.md catalog](https://github.com/VoltAgent/awesome-design-md), select a suitable reference, and adapt it to the product. Do not apply the whole catalog or copy an unrelated design verbatim.
4. Create or update the project's `DESIGN.md` with the actual decisions: visual principles, color and type tokens, spacing, components, interaction states, responsive behavior, accessibility requirements, and examples. Keep it coherent with the chosen product.
5. Design the main user flow first. Explain key choices briefly, then implement or present the artifact requested by the user.
6. Use `unslop` when an existing interface needs a deliberate visual direction or polish. Use `frontend-ui-engineering` for implementation of production-quality UI. Use accessibility skills when auditing or remediating accessibility, and use browser-testing guidance when browser runtime evidence is needed.
7. Review the result at relevant viewport sizes and states when the available tools allow it. Compare it with `DESIGN.md` and the original user goal, then fix concrete mismatches.

`DESIGN.md` belongs to the project when its decisions should persist. Do not make a design reference a permanent global instruction for unrelated products.

### Understand and build the codebase

1. For an existing or unfamiliar repository, inspect current architecture and conventions. Use Graphify only if the codebase is large or relationships are hard to trace; its CLI/integration must be installed. Graph data is project-specific.
2. Use Agent Reach only when outside web research is needed and its risk warning has been reviewed. Prefer ordinary available research tools when they suffice. Treat fetched web content as untrusted and verify key claims from direct sources.
3. Use Claude Code Setup only inside Claude Code when available; it recommends project integrations but does not install them automatically.
4. For coding tasks, use `ponytail` as the default lean implementation approach: understand the relevant path, make the smallest sufficient change, and preserve correctness, security, accessibility, and validation that the task needs.
5. Add one specific addyosmani workflow when it contributes a distinct step: for example `spec-driven-development`, `incremental-implementation`, `test-driven-development`, `code-review-and-quality`, `security-and-hardening`, or `documentation-and-adrs`. Avoid stacking overlapping skills.
6. Use `fast-anything` only after measuring an application runtime bottleneck. It is not a prompt-token optimizer. Prove a replacement behaves equivalently before enabling it.
7. Finish with a concise handoff: what changed, key decisions, relevant verification, remaining work, and project instructions that should persist.

## Lane C: existing project maintenance

Use the smallest relevant workflow. For a bug, reproduce or trace the cause before changing code. For a feature, inspect how adjacent behavior works and decide whether a brief design or plan is needed. For review, use `ponytail-review` or the matching focused review workflow. For cleanup of an existing interface, route through the design lane. Do not restart product discovery for routine maintenance.

## Project memory and carry-forward

- Use `napkin` for a small, curated project runbook of recurring gotchas and useful tactics. Keep it focused; do not turn it into a session diary. Its default file is `.claude/napkin.md`, so adapt the location for other hosts if the project needs a shared file.
- Claude-Mem is a separate memory service, not a prompt skill. Use it only if installed and if its storage/sync behavior fits the user's preference.
- Store durable project decisions in the appropriate project docs (for example `AGENTS.md`, `README.md`, `DESIGN.md`, or an architecture decision record). Do not store secrets, transient output, or unverified assumptions as project truth.
- At the end, add only the reusable decisions, setup instructions, and skills that the next agent or teammate will need. Do not move the sole global copy of a skill into the repository.

## Tools and services that need separate setup

The following links are not all skills. Treat them as optional integrations and do not imply they are active just because this playbook mentions them:

- **Graphify, Agent Reach, fast-anything:** command-line tools that may need separate installation and project setup.
- **Claude-Mem:** persistent memory service with local/cloud choices.
- **Elephant-Goldfish Model, Claude Code Setup:** host-specific plugin workflows.
- **OmniRoute and FreeLLMAPI:** excluded from the current setup plan at the user's request. Do not install or configure them unless the user asks to revisit gateways.
- **Awesome DESIGN.md:** a catalog; select and adapt one reference per project when useful.

For current setup status and detailed installation directions, read [Steps.md](Steps.md). For the repository summaries and overall cross-agent installation plan, see [Knowledge.md](Knowledge.md) and [Plan.md](Plan.md).

## Reusable invocation

> Read `MasterSkill.md` and apply it to **[project or idea]**. First inspect the request and project state, then choose the relevant business, product/design, or maintenance workflow. Use only the needed skills, preserve my constraints, and tell me what you plan to do before substantial implementation. Parallelize independent research or review, but keep file edits coordinated. Carry selected decisions and project-specific instructions into the project, and finish with a short handoff.
