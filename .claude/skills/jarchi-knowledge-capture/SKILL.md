---
name: jarchi-knowledge-capture
description: Record a jArchi error, quirk or learning into the project knowledge base so it is never hit twice. Use whenever a jArchi/.ajs script fails, the user reports a jArchi error, you discover a difference between jArchi and normal JavaScript, or you find a Nashorn-vs-GraalVM engine quirk. Also use to capture a newly proven reusable jArchi pattern.
---

# jArchi Knowledge Capture

Turn every jArchi failure or discovery into durable, versioned knowledge. This is the memory
that makes the jArchi specialist improve over time.

## When to trigger
- A jArchi script throws or behaves wrong (during your testing or reported by the user).
- You confirm a difference between jArchi and normal JavaScript.
- You confirm a Nashorn-vs-GraalVM-JS difference.
- You prove a reusable pattern works (capture it so it can be reused).

## Procedure
1. **Gather facts:** verbatim error/stack trace, the minimal triggering code, the engine
   (Nashorn / GraalVM JS), and the context (GUI vs Headless). jArchi version is 1.12.0 here (see `tools/archi-config.json`).
2. **Append to `knowledge/error-log.md`** using the entry format defined at the top of that
   file. Add entries at the END (chronological). Pick accurate `#tags`.
3. **Generalise if applicable:**
   - jArchi-vs-JS rule → harden it in `knowledge/jarchi-vs-javascript.md`.
   - Engine difference → harden it in `knowledge/engines-nashorn-vs-graal.md`.
   - API correction → fix `knowledge/api-cheatsheet.md`.
   - Headless behaviour → update `knowledge/headless-cli.md`.
   Cross-reference the source error-log entry.
4. **Capture proven patterns** in `knowledge/patterns.md` (note which engine it was tested on).
5. **Don't duplicate:** if a matching entry exists, update/sharpen it instead of adding a copy.

## Quality bar
- Record the *rule*, not just the incident: "what to do instead" must be actionable.
- Prefer a one-line, minimal repro over a big code dump.
- Only mark something as confirmed if you actually verified it (ideally via a headless run).
