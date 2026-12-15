# FeatureIdeas.md

This is an idea parking lot only. Entries do not alter the implementation plan until explicitly accepted.

## Idea template

### Title

- **Description:**
- **Motivation:**
- **Technical notes:**
- **Status:** parked
- **Dependencies:**
- **Open questions:**

## Adopted ideas

### Direct UC execution

- **Description:** Run checked UC in memory without translating it to a target language.
- **Motivation:** Give new users an immediate way to run their first program.
- **Technical notes:** The CLI interpreter consumes typed functions and uses the existing project resolver.
- **Status:** accepted by LeafyPaw and implemented as [uc run](docs/direct-run.md).
- **Dependencies:** Semantic analysis and the UC CLI.
- **Open questions:** Should Studio expose direct execution as its own run profile?

## Parked ideas

### Generate project guidance for coding agents

- **Description:** Automatically create a Markdown guide in each UC project for coding agents, describing the project layout, configured targets, build commands, conventions, and relevant limitations.
- **Motivation:** Help agents understand a UC project correctly without requiring users to restate its setup and constraints in every task.
- **Technical notes:** Consider a generated `AGENTS.md` or another clearly named guide, with content derived from the project manifest and compiler metadata. Define how regeneration preserves user edits and when the guide is refreshed.
- **Status:** parked
- **Dependencies:** Project manifest and source metadata; a documented regeneration and ownership policy.
- **Open questions:** Should this be automatic at project creation, refreshed on demand, or both? Which parts should users be able to customize?

### Cross-target comparison

- **Description:** Compare the same program in direct UC, Python, JavaScript and Rust and highlight the first output difference.
- **Motivation:** Show users when a translation changes behavior.
- **Technical notes:** Require explicit execution and report missing runtimes separately.
- **Status:** parked
- **Dependencies:** Direct execution, source maps and installed target tools.
- **Open questions:** Compare stdout only or also runtime traps and selected variables?

### UC playground in Studio

- **Description:** Run a scratch UC buffer with no project creation, generated files or installed target runtime.
- **Motivation:** Make examples and small experiments immediate.
- **Technical notes:** Use the direct interpreter with a stop control and visible limits.
- **Status:** parked
- **Dependencies:** In-memory source input and cancellable execution.
- **Open questions:** Should scratch buffers be recoverable after closing Studio?

### Execution timeline

- **Description:** Step through a recorded UC run and inspect how a variable changed across loop iterations and calls.
- **Motivation:** Help users understand where a result first diverged from expectations.
- **Technical notes:** Keep a bounded, opt-in trace in memory.
- **Status:** parked
- **Dependencies:** Interpreter events and source coordinates.
- **Open questions:** Record all variables or only selected watches?
