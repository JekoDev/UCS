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

## Parked ideas

### Generate project guidance for coding agents

- **Description:** Automatically create a Markdown guide in each UC project for coding agents, describing the project layout, configured targets, build commands, conventions, and relevant limitations.
- **Motivation:** Help agents understand a UC project correctly without requiring users to restate its setup and constraints in every task.
- **Technical notes:** Consider a generated `AGENTS.md` or another clearly named guide, with content derived from the project manifest and compiler metadata. Define how regeneration preserves user edits and when the guide is refreshed.
- **Status:** parked
- **Dependencies:** Project manifest and source metadata; a documented regeneration and ownership policy.
- **Open questions:** Should this be automatic at project creation, refreshed on demand, or both? Which parts should users be able to customize?
