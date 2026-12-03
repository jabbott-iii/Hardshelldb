@AGENTS.md

## Claude Code specifics

The project rules are in `AGENTS.md`, imported above and shared with other coding agents. This
section covers what is specific to Claude Code.

The rules and skills in `.claude/` are copies from
[Doctrina](https://github.com/jabbott-iii/Doctrina), a shared library of rules and skills. Edit
only a rule's "Project details" section here; change its general text in Doctrina, then copy the
new version over. Never edit a copied skill here, because skills read their values from the rules.

**Rules** in `.claude/rules/` load on their own. A rule without `paths` front matter loads in
every session; the others load when you open a file that matches.

| Rule | Loads for | Covers |
| :- | :- | :- |
| `writing.md` | Every session | All prose: docs, comments, messages, and commit messages |
| `commits.md` | Every session | Commit messages, splitting work into commits, and which Git commands agents may run |
| `dependencies.md` | Every session | Everything the project uses but didn't write |
| `testing.md` | Every session | Never weakening a test, coverage, strict tests, fuzzing, and CI |
| `pair-programming.md` | Every session | Working with the user: plans, decisions that are theirs, and small checked steps |
| `rust.md` | Rust source, manifests, and toolchain files | How to write Rust here |
| `roadmap-and-docs.md` | `docs/`, `AGENTS.md`, `CONTRIBUTING.md`, `README.md`, and diagrams | The roadmap, decision records, specs, and status |

**Skills** in `.claude/skills/`:

| Skill | Use it to… |
| :- | :- |
| `/next-task [task-id]` | Pick the next unblocked roadmap task, or the one named, and carry it through the definition of done |
| `/build-roadmap-and-docs [piece]` | Build missing planning documents |
| `/fix-doc-drift [scope]` | Find and correct statements in the docs that no longer match the code or the records |
| `/phase-gates [plan or milestone]` | Show or evaluate the milestone gates in the roadmap |
| `/draw-diagrams [file or view]` | Draw the architecture diagrams as Mermaid in `diagram/` |
| `/sweep-code [scope]` | Find and fix bugs and dead code |
| `/security-sweep [scope]` | Find and patch vulnerabilities |
| `/simplify-code [scope]` | Simplify code without losing behavior |
| `/set-up-github [pieces]` | Write or update the files GitHub reads |
| `/build-language-packs [languages]` | Translate user-facing text as draft language packs |
| `/build-course [description]` | Build a course; hardshellDB hasn't adopted the rule it needs |

**Working style:**

- Agents stage and commit only when the user asks, and never push, rebase, merge, or tag
  (`.claude/rules/commits.md`).
- When an acceptance criterion needs an OS this session can't run, build it, and say which checks
  still need that OS.
- Run long campaigns, such as large `cargo xtask crash` runs or long fuzz runs, in the
  background, and report the seed and the iteration count actually reached.
