<div align="center">

![Diligently](web/public/og.png)

# Diligently

**Tailor your CV and cover letter to a job, and apply from your phone.**

[cv.meritlab.net](https://cv.meritlab.net)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

</div>

## What it does

Paste a job link or posting. Diligently reads the job, compares it with your CV, rewrites the bullets that matter, researches the company, and drafts a cover letter. Both documents are typeset with LaTeX, so the PDF you see on your phone is exactly the one you download and attach, and it looks the same on a laptop.

- **Match score**: how well the tailored CV fits the job, before and after.
- **Review**: each rewrite next to your original, one tap to keep either.
- **Gaps**: requirements your CV does not show yet. Say what you have, in your words, and it becomes a bullet.
- **Download**: the CV and the letter, each on its own or both, as PDF or DOCX.
- **Track**: jobs you applied to, with a follow-up reminder and a drafted note.

### What reaches your CV

Suggested rewrites and the suggested summary are in the tailored CV until you keep your original. Each one is marked as not looked at until you open it, and the download sheet says how many you have not looked at. A bullet for a gap joins the CV only when you add it. Your master CV is never changed by tailoring.

Tailoring aims at the closest match to the job, so a rewrite, the summary or the letter may add a skill the job asks for or a moderate metric your CV does not state. Each one says what it added, as "Added to match the job", so you know what you will need to back up. Numbers are also checked in code after the model answers, so a figure the model did not list is still named. Bullets you write for a gap use only your own words. See [the decision](docs/decisions/2026-12-02-tailoring-stretches-to-the-job.md).

## How it is built

One service: a Rust API that also serves the web app from the same origin.

| Path | What | Stack |
|---|---|---|
| `backend/` | API, job worker, emails, LaTeX and DOCX rendering | Rust, Axum, SQLx, Tectonic |
| `web/` | The web app, phone first | React 19, TanStack Query, CSS Modules, Vite |
| `e2e/` | Browser tests in Microsoft Edge across five viewports | Playwright |
| `docs/` | API reference, decision journal, lessons, brand | Markdown |

It runs against Postgres and an S3-compatible bucket. AI is Anthropic's Claude, company research uses Tavily, and email goes through Resend. Sessions are opaque cookies, every row belongs to one user and the schema enforces it, and migrations run when the API starts.

## Run it locally

You need [Docker](https://docs.docker.com/get-docker/) and, optionally, [just](https://github.com/casey/just).

```bash
git clone https://github.com/Talktodre-ops/diligently-jobs.git
cd diligently-jobs
bash scripts/setup.sh        # creates backend/.env from the example
```

Put an Anthropic key in `backend/.env` as `ANTHROPIC_API_KEY` (from [console.anthropic.com](https://console.anthropic.com)), and optionally a Tavily key as `TAVILY_API_KEY` for company research. The local stack brings its own database and bucket, so nothing else is required.

```bash
just up                       # or: mkdir -p backend/.outbox && docker compose up -d
just seed you@example.com "a long enough password"
```

Open <http://localhost:5190> and sign in. The first start compiles the API, which takes a few minutes. Emails are written to `backend/.outbox/` instead of being sent. `just logs api` follows the API, and `just down` stops everything (data stays in Docker volumes).

To run against a real Postgres and bucket instead (Neon and Cloudflare R2, for example), fill in `DATABASE_URL` and the `R2_*` values in `backend/.env` and start with `just up-neon`. Every setting is described in [`backend/.env.example`](backend/.env.example).

## Tests

```bash
just check                    # everything that gates a commit
backend/scripts/test.sh       # backend only, against throwaway local services
backend/scripts/test.sh --test it google::   # one area
just e2e                      # browser tests in Edge
```

The backend's integration tests are one test program under `backend/tests/it/`, and builds use at most four jobs, so a full run fits beside a browser and an editor. Set `CARGO_BUILD_JOBS` to change that.

## Deploy

Production runs on Railway from `main`, built from the root [`Dockerfile`](Dockerfile), with a health check on `/health`. A merge to `main` deploys once CI passes. The production settings are the ones in `backend/.env.example`, set as Railway variables.

## Docs

- [`docs/api.md`](docs/api.md): every route, its request and its answer.
- [`docs/decisions/`](docs/decisions/): what we chose and why.
- [`docs/lessons/`](docs/lessons/): what went wrong, and the rule we took from it.

## The desktop app

Diligently started as a Tauri desktop app that talked to Anthropic with your own key. It is archived on the [`desktop-app-archive`](https://github.com/Talktodre-ops/diligently-jobs/tree/desktop-app-archive) branch and no longer works with this backend, which only accepts browser sessions. Its shell began as a fork of [Pluely](https://github.com/iamsrikanthnani/pluely) (MIT); the notice is kept with it on that branch.

## License

[MIT](LICENSE) © 2026 ANDERSON Victor.
