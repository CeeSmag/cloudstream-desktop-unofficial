# log_capture

A test-only helper (taken as a `dev-dependency`): `captured(work)` runs `work` and returns what the
calling thread logged meanwhile, as formatted text and as the level of every event. Tests use it to prove
that a secret never reaches a log line and that an expected answer is not reported as a warning or error.

One global subscriber is installed once per test binary and always listens; each capturing thread
collects only its own events. A scoped subscriber per test is not used: `tracing` caches per call site
whether anyone listens, and a test running in parallel could leave a call site cached as "nobody
listens" while another test's scoped subscriber is being set up, so a capture would miss events. The global
one is set up next to a silent one for the same reason (see `silent`).
