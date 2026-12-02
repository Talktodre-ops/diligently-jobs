# Diligently decision journal

One decision per file, named `YYYY-MM-DD-<slug>.md`, with frontmatter (`date`,
`status`: proposed | accepted | superseded | deferred, `tags`) and the sections
Context, Decision, Why, Rejected and Revisit when. A changed decision is edited
in place or superseded by a new record that links back. Records are never
deleted. What went wrong, or nearly did, goes in `../lessons/`.

## Index

- [[2026-11-12-tests-run-on-local-services-only]]: per-test Postgres databases and an S3 emulator on localhost, never Neon or R2
- [[2026-11-12-opaque-cookie-sessions]]: random tokens in an HttpOnly cookie, hashed in Postgres; revocation is a row delete
- [[2026-11-12-tenancy-by-user-id]]: user_id on every row, composite keys to the parent, legacy data claimed explicitly
- [[2026-11-12-platform-ai-with-metering]]: platform keys, a ledger per AI call, kill switch, daily cap, plan limits as data
- [[2026-11-12-nothing-reaches-the-cv-without-a-decision]]: (superseded in part) tailored CV is master plus decisions only; generated text may not invent numbers, enforced in code
- [[2026-11-12-row-level-security-deferred]]: not yet; scoped queries, composite keys and the isolation gate hold the line, with the path written down
- [[2026-11-30-suggestions-count-until-you-keep-the-original]]: rewrites and the summary are in the CV until the user keeps the original; gap bullets stay opt-in; (its number rule superseded by 2026-12-02)
- [[2026-12-02-tailoring-stretches-to-the-job]]: rewrites, summary and letter may add skills and moderate metrics to match the job, each one listed as "Added to match the job"; gap bullets keep to the candidate's words
