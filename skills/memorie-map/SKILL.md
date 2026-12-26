---
name: memorie-map
description: "Fill in the project's map in Memorie. Use when the user asks for it, or when memory_map lists many gaps that the task needs."
---

# Build the map

1. Read the guide first: `memory_guide` with `{"topic":"build-map"}`. It has the order, the batch format and the limits.
2. Call `memory_map`. Its list of gaps is your work list, most important first.
3. Read the project's own documents (README, docs, main manifest): they say what it is for and which decisions were made, with their reasons.
4. Read just enough of each file to say what it is for, many at once with `memory_gather` (outlines first), then send what you confirmed with `memory_learn`. One batch per step, so everything sent is kept if you stop.
5. Fix and resend only the items the reply rejects.
6. Call `memory_map` again and stop when the main folders, key files and flows are described. Small, obvious files can stay as they are.

Write meaning only, from what you read; leave a field empty when the project does not say it. Memorie measures sizes, imports and dates, and draws the picture. Keep secrets, personal data and pasted code out.

Without `memory_*` tools, use the shell: `memorie guide build-map`, `memorie map`, `memorie gather --outline <file>`, and `memorie learn` with the batch object as JSON on standard input.
