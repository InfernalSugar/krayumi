# ADR-0016 — Optional AI critique, with the person's own account

**Status:** Accepted (2026-12-06, by the owner). Amends ADR-0002.

## Context
ADR-0002 kept all grading and critique to maths and hand-written rules. S15-T01 ("Check my
drawing") critiques original drawings, where there's no reference to measure against, and
the owner decided AI critique should be possible there, as long as it's the person's choice
and the person's account.

## Decision
- **Check my drawing has two kinds of check, both off by default**, each switched on in
  Settings › Drawing checks:
  - **With maths:** the app's own rules (`crates/critique`), as ADR-0002 describes: free,
    offline, explainable, the same answer each time. Each rule can be switched off.
  - **With AI:** a vision model's critique, through the person's own account only:
    - their **ChatGPT subscription**, through OpenAI's own Codex app (`codex exec`), which
      they install and sign in to themselves; Krayumi runs it in its read-only sandbox in a
      private temporary folder holding only the picture, and asks it to look only at that;
    - their own **OpenAI API key** (or another service speaking OpenAI's chat API, at an
      address they give);
    - their own **Claude API key** (Anthropic's Messages API).
- **What's sent:** only when the person presses Check my drawing, and only the picture
  (shrunk to 1568 px) and its size, to the service they chose; no text from the project
  (names could carry instructions to the AI). Nothing goes to Krayumi's own servers.
- **Keys** stay on the computer, in `ai.json` in the config folder (readable by the person
  only), one per service and only ever sent to it (a custom OpenAI-compatible address must
  be `https://`, or `http://` to this computer); never in settings, projects or bug reports.
- **The reference-based grade stays maths-only** (the score out of 10, drills, daily and
  lobby scores): ADR-0002 still holds there. AI answers are shown as advice, never as a
  score, and labelled as the AI's opinion.
- Answers come back as JSON in a fixed schema (summary, praise, fixes with places), so they
  show in the same card and as marks over the canvas like the maths findings.

## Why
- Original drawings can't be measured against anything; a vision model's general critique
  complements the narrow rules.
- Off by default and on the person's own account keeps the app free to run, private by
  default, and honest about where advice comes from.

## Consequences
- The native app can talk to OpenAI and Anthropic (and run the Codex app) when, and only
  when, the person turns this on.
- No AI in shared or competitive features (lobbies, daily scores), where fairness needs the
  same rules for everyone.
