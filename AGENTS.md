<!-- gitnexus:start -->
# GitNexus — Code Intelligence

This project is indexed by GitNexus as **filescope** (404 symbols, 1272 relationships, 35 execution flows).

> Index stale? Run `node .gitnexus/run.cjs analyze --index-only` from the project root — it auto-selects an available runner. No `.gitnexus/run.cjs` yet? Bootstrap with `npx`, `bunx`, or `pnpm dlx` — e.g. `bunx gitnexus@latest analyze` (npm 11 npx crash; #1939).

## Always Do

- **MUST run impact before editing.** Use `impact({target: "symbolName", direction: "upstream"})` or `node .gitnexus/run.cjs impact "symbolName" --direction upstream --repo .`; report callers, processes, and risk. Never substitute grep for graph analysis.
- **MUST analyze graph changes before committing.** Use `detect_changes({scope: "all"})` (MCP) or `node .gitnexus/run.cjs detect-changes --scope all --repo .` (CLI fallback). `partial: true` or `truncated: true` is not a clean check — a zero means unseen, not unaffected; re-run it. For regression review: `detect_changes({scope: "compare", base_ref: "main"})` or `node .gitnexus/run.cjs detect-changes --scope compare --base-ref "main" --repo .`.
- MUST warn on HIGH/CRITICAL `risk` pre-edit; never use `riskSharedAxes` to waive a HIGH/CRITICAL `risk` warning. Compare File/symbol: MCP File omits axes; Graph-RAG expands File.
- **MUST treat `risk: UNKNOWN` as unresolved, not as low.** An empty caller set is not evidence the symbol is unused — it can also mean the callers are not resolvable by the index (plain-object property access, dynamic dispatch, cross-language calls). `impact` pairs `UNKNOWN` with a `riskNote` saying so. Confirm with a text search before treating the symbol as safe to change or delete; do not proceed on the strength of a zero.
- **MUST use `query({search_query: "concept"})` for concepts/flows, `context({name: "symbolName"})` for a named symbol, or `impact` for blast radius, on read-only callers, dependencies, imports, or execution flow.** Graph first; text search only for empty/`UNKNOWN`/literals.
- For security review, `explain({target: "fileOrSymbol"})` lists taint findings (source→sink flows; needs `analyze --pdg`).

## Never Do

- NEVER edit a function, class, or method before MCP/CLI impact analysis.
- NEVER ignore HIGH or CRITICAL risk warnings from impact analysis, and never read `UNKNOWN` as an all-clear — it means the walk could not answer, which is the one verdict that requires confirming by other means.
- NEVER rename symbols with find-and-replace — use `rename` which understands the call graph.
- NEVER commit before MCP/CLI graph change analysis.

## Resources

| Resource | Use for |
| --- | --- |
| `gitnexus://repo/filescope/context` | Codebase overview, check index freshness |
| `gitnexus://repo/filescope/clusters` | All functional areas |
| `gitnexus://repo/filescope/processes` | All execution flows |
| `gitnexus://repo/filescope/process/{name}` | Step-by-step execution trace |

## CLI

| Task | Read this skill file |
| --- | --- |
| Understand architecture / "How does X work?" | `.agents/skills/gitnexus-exploring/SKILL.md` |
| Blast radius / "What breaks if I change X?" | `.agents/skills/gitnexus-impact-analysis/SKILL.md` |
| Trace bugs / "Why is X failing?" | `.agents/skills/gitnexus-debugging/SKILL.md` |
| Rename / extract / split / refactor | `.agents/skills/gitnexus-refactoring/SKILL.md` |
| Tools, resources, schema reference | `.agents/skills/gitnexus-guide/SKILL.md` |
| Index, status, clean, wiki CLI commands | `.agents/skills/gitnexus-cli/SKILL.md` |

<!-- gitnexus:end -->


## How to respond to user
 - Always keep the responses super short and to the point.
 - Do not start implementing something without reaching a shared understanding with user without explicit approval.
 - If you report a problem, lead with example and always with atleast one solution.
 - Never touch git without explicit approval.

## Release specifications

- For Filescope release planning and spec-writing tasks, use the `$filescope-specs` skill when available. It loads the maintained repository standard/template before writing and includes ignored spec directories in discovery.
- Use `docs/specs/README.md` as the writing, implementation, and validation standard for every version, based on the 0.7.0 specs. Start feature specs from `docs/specs/TEMPLATE.md`.
- Keep one canonical roadmap at `docs/specs/<version>/README.md`, with priorities, implementation order, separate Status/Validation columns, and links to bounded feature specs.
- Include Baseline, Done, Out of scope, named Red checks, Green, Refactor, and Manual acceptance. Keep unresolved decisions explicit. Require modular code, component reuse, and maintainable architecture.
- For implementation: one spec per session; tests before missing behavior; full checks and manual test instructions before handoff. Do not take the next spec or commit without the user's instruction. A documentation review may update multiple specs together.
- Preserve release archives and their evidence. Never mark manual validation passed from automated checks alone or silently change agreed release scope.
