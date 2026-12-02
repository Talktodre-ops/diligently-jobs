# Diligently API

Reference for the web app. Paths are relative to the API origin. Every body is
JSON unless noted. The integration tests in `backend/tests/` exercise every
endpoint listed here and are the executable version of this document.

## Conventions

**Sessions.** Signing up, signing in and resetting a password set an HttpOnly
`dl_session` cookie. Send requests with credentials (`fetch(..., { credentials:
"include" })`). JavaScript never sees the token. A request without a valid
session gets `401 unauthorized`.

**Verified email.** Endpoints marked *verified* spend AI or upload files and
answer `403 email_not_verified` until the user has confirmed their email.

**Origin.** POST, PUT, PATCH and DELETE must come from an origin listed in
`ALLOWED_ORIGINS` (default `APP_BASE_URL`). Browsers send it automatically.
Anything else gets `403 origin_not_allowed`.

**Errors.** Every failure has the same shape:

```json
{ "error": { "code": "invalid_input", "message": "Use at least 10 characters", "field": "password" } }
```

Branch on `code`; show `message`; `field` names the input when there is one.

| Status | code | Meaning |
|---|---|---|
| 400 | `bad_request` | Malformed JSON, wrong types, bad id in the path |
| 400 | `invalid_code` (field `code`), `too_short` (field `file`) | A specific input was wrong |
| 401 | `unauthorized` | No session, or it ended |
| 403 | `email_not_verified`, `origin_not_allowed` | Not allowed |
| 404 | `not_found` | Missing, or belongs to someone else (never distinguished) |
| 404 | `provider_disabled` | Google sign-in is not configured on this server |
| 409 | `email_taken`, `pipeline_not_failed` | Conflicts with current state |
| 410 | `code_expired` | The verification code expired, was used up, or was never sent |
| 413 | `too_large` | JSON body over 1 MiB |
| 422 | `invalid_input` (with `field`), `token_invalid`, `no_master_cv`, `plan_limit_reached`, `ai_declined`, `link_unreadable`, `no_letter`, `no_summary`, `no_suggestion`, `company_unknown`, `nothing_found` | Understood but cannot be done |
| 429 | `rate_limited`, `too_many_jobs` | Slow down; see `Retry-After`. `too_many_jobs`: 20 jobs are already queued or running for this user |
| 503 | `ai_unavailable`, `ai_failed`, `web_failed`, `timeout` | A dependency is down or paused; try again |

**Polling.** Long work runs as a background job. The response carries a
`job_id`; poll `GET /v1/jobs/{id}` every second or two until `status` is `done`
or `failed`.

**Ids** are UUIDs. Timestamps are RFC 3339 in UTC.

## Accounts (Welcome, Sign up, Verify email, Sign in, Settings)

| Method and path | Body | Response |
|---|---|---|
| `POST /v1/auth/signup` | `{ email, password }` | `201 { user }`, sets cookie, sends a verification email (code and link) |
| `POST /v1/auth/signin` | `{ email, password }` | `200 { user }`, sets cookie. Wrong email or password share one 401 |
| `POST /v1/auth/signout` | none | `204`, clears cookie |
| `GET /v1/auth/me` | | `{ user }` |
| `POST /v1/auth/verify` | `{ token }` from the email link | `{ ok: true }`. Works without a session |
| `POST /v1/auth/verify-code` | `{ code: "123456" }` | `{ user }` now verified. Signed in. `400 invalid_code`, `410 code_expired`, `429`. Already verified: `200 { user }` |
| `POST /v1/auth/resend-verification` | none | `202 { ok: true }`; a new code replaces the old one |
| `POST /v1/auth/forgot-password` | `{ email }` | `202 { ok: true }` whether or not the account exists, in the same time: the email is sent after the answer |
| `POST /v1/auth/reset-password` | `{ token, password }` | `{ user }`, signs this device in and every other device out |
| `POST /v1/auth/change-password` | `{ current_password, new_password }` | `{ ok: true }`, other devices signed out |
| `POST /v1/auth/change-email` | `{ new_email, password }` | `202`; nothing changes until the new address confirms |
| `POST /v1/auth/confirm-email` | `{ token }` | `{ ok: true }` |
| `GET /v1/auth/sessions` | | `{ sessions: [{ id, user_agent, ip, created_at, last_seen_at, current }] }` |
| `DELETE /v1/auth/sessions/{id}` | | `204` |
| `POST /v1/auth/sessions/revoke-others` | none | `{ revoked: n }` |
| `GET /v1/auth/providers` | | `{ google: true\|false }`. Public |
| `GET /v1/auth/google/start?next=/path` | | `302` to Google. `404 provider_disabled` when off |
| `GET /v1/auth/google/callback?code=&state=` | | `302` to `APP_BASE_URL` + `next` with the session cookie set, or to `/signin?error=google` |

`user` is `{ id, email, email_verified, plan, created_at, has_password, google_connected, password_changed_at }`;
`password_changed_at` is null for a Google-only account or when unknown. Passwords are 10 to
128 characters and may not equal the email. Email links point at
`APP_BASE_URL` + `/verify-email?token=`, `/reset-password?token=` and
`/confirm-email?token=`; the web app posts the token back.

**Verification code.** The sign-up and resend email is one message, subject
`<code> is your Diligently code`, with a 6-digit code on its own line and then
the `/verify-email?token=` link. Either one verifies. The code lasts 30 minutes,
a new send replaces it, and five wrong tries use it up (then `410`). Checks are
limited per user and per IP.

**Google sign-in.** Off unless `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` are
set; check `GET /v1/auth/providers` before showing the button. Send the browser
(a full navigation, not fetch) to `/v1/auth/google/start?next=/where/to/land`.
`next` must be a path starting with a single `/`; anything else becomes `/`.
The redirect URI registered with Google is `APP_BASE_URL` +
`/v1/auth/google/callback`. Google must report the email as verified. Then:
an account already linked to that Google user signs in; an account with that
email that is verified gets linked and signs in; an account with that email
that was never verified gets linked and verified, loses its password and every
session (whoever registered it did not prove they own the address), then signs
in; otherwise a new verified account without a password is created. A
Google-only account cannot sign in with a password until it sets one through
forgot-password. Any failure lands on `/signin?error=google` with no detail.

## Profile and settings (Onboarding targets, Profile, Settings)

`GET /v1/profile` and `PATCH /v1/profile` return `{ profile }`:

```json
{ "full_name": "Ada Okafor", "headline": "Senior Backend Engineer", "location": "Lagos",
  "target_roles": ["Backend Engineer"], "work_settings": ["remote", "hybrid"],
  "open_to": ["Remote anywhere", "United Kingdom"],
  "paper_size": "a4", "theme": "system",
  "notifications": { "follow_ups": true, "weekly_summary": true, "running_low": true, "product_news": false },
  "reminders": { "follow_up_days": 7, "send_hour": 9, "time_zone": "Africa/Lagos", "skip_weekends": true },
  "writing": { "spelling": "en-GB", "letter_tone": "direct" },
  "onboarding_step": "check", "updated_at": "..." }
```

`notifications`, `reminders` and `writing` merge field by field on PATCH.
`follow_up_days` is 5, 7, 10 or 14; `send_hour` is 9, 13 or 18 (local time);
`time_zone` is an IANA name the database knows, or null (UTC is used);
`spelling` is `en-GB`, `en-US` or null (inferred from `location`: United
States, USA, US or Canada mean `en-US`); `letter_tone` is `direct`, `warm` or
`formal`. A bad value is `422 invalid_input` with `field`. The pipeline's
first letter uses `letter_tone`, and every prompt that writes text the user
sends (rewrites and summary, gap bullets, cover letter, follow-up) is told to
use British or American spelling from `spelling`.

PATCH changes only the fields sent; an empty string clears a text field.
`paper_size` is `a4` or `letter`; `theme` is `system`, `light` or `dark`;
`work_settings` items are `remote`, `hybrid`, `onsite`; `open_to` is null or up
to 10 places of 1 to 80 characters each (null or `[]` clears it, and it reads
back as null); `onboarding_step` is `upload`, `check`, `targets`, `first_job` or
`done`. Unknown fields are refused.

`GET /v1/usage` (Settings plan card): `{ plan, applications_this_month, monthly_limit, resets_on }`.

## Master CV and upload (Onboarding upload and check, Profile)

| Method and path | Body | Response |
|---|---|---|
| `POST /v1/cv/upload` *verified* | multipart, one `file` field: PDF, DOCX or plain UTF-8 text (`.txt`, `text/plain`, at least 200 characters after trimming), up to 5 MB | `202 { upload, job_id }`; text shorter than that is `400 too_short` |
| `GET /v1/cv/uploads/{id}` | | `{ upload: { id, filename, kind, status, error, cv_version_id, ... } }`; `status` is `queued`, `reading`, `done` or `failed` |
| `GET /v1/cv/master` | | `{ cv: { id, doc, issues, updated_at } }` or `422 no_master_cv` |
| `PUT /v1/cv/master` | `{ doc }` | same as GET; saves a new version |

`doc` is the ResumeDoc used everywhere a CV appears:

```json
{ "header": { "name": "Ada Okafor", "title": "Senior Backend Engineer", "email": "ada@example.com",
              "phone": null, "linkedin": { "url": "https://linkedin.com/in/ada", "display": "linkedin.com/in/ada" },
              "github": null, "website": null },
  "summary": "...",
  "experience": [{ "role": "...", "company": "...", "location": null, "start": "2021", "end": "Present", "bullets": ["..."] }],
  "education": [{ "institution": "...", "location": null, "degree": "...", "start": null, "end": null }],
  "skills": [{ "label": "Languages", "items": ["Go", "Rust"] }],
  "projects": [{ "name": null, "description": "...", "link": null }] }
```

`issues` (Check screen) is `[{ path: "experience[1]", message: "Dates are missing for Kestrel." }]`.
`kind` is `pdf`, `docx` or `txt`; the web app sends pasted text as `cv.txt`.
After a successful upload the profile moves to `onboarding_step: "check"`, and
`full_name`, `headline` and `location` are filled from the CV header where the
profile has none yet.

## New job and Running

`POST /v1/applications/start` *verified*

```json
{ "jd_text": "the full posting (200 to 30,000 characters)", "research": true, "letter": true }
```

or `{ "url": "https://..." }` instead of `jd_text`. Needs a master CV and room in
the monthly plan limit. Response `202 { application_id, job_id, progress }`.

`GET /v1/jobs/{id}` returns `{ id, kind, status, result, attempts, max_attempts, progress }`.
For the pipeline, `progress` is the Running screen:

```json
[ { "key": "read_job", "label": "Reading the job", "status": "done" },
  { "key": "compare", "label": "Comparing it with your CV", "status": "running" },
  { "key": "rewrite", "label": "Rewriting your strongest bullets", "status": "pending" },
  { "key": "research", "label": "Researching the company", "status": "pending" },
  { "key": "letter", "label": "Drafting your cover letter", "status": "skipped" } ]
```

Step status is `pending`, `running`, `done`, `skipped` or `failed`. A failed
pipeline retries once on its own; after that `POST /v1/applications/{id}/pipeline/retry`
*verified* queues it again and returns `{ job_id, progress }`.

## Workspace

`GET /v1/applications/{id}/brief`:

```json
{ "application": { "id": "...", "company": "Halcyon Health", "role": "Senior Backend Engineer",
                   "status": "draft", "source_url": null, "location": "Remote", "summary": "...", "created_at": "..." },
  "pipeline": { "job_id": "...", "status": "done", "progress": [] },
  "score": { "before": 72, "projected": 86, "current": 78, "rescored": null, "decided": 1, "pending": 2 },
  "rewrites": { "total": 2, "pending": 1, "accepted": 1, "kept": 0, "edited": 0 },
  "summary": { "proposed": true, "status": "pending" },
  "gaps": { "total": 3, "missing": 2, "partial": 0, "unanswered": 2, "top": ["GraphQL API design"] },
  "research": { "overview": "...", "talking_points": 3 },
  "letter": { "id": "...", "tone": "direct", "words": 240 } }
```

Suggestions are in the CV until the user keeps their original: a `pending`
rewrite or summary has not been looked at yet but is applied to the CV, the
files and the score. `score.decided` counts suggestions in the CV (pending,
accepted or edited) and `score.pending` the ones not looked at yet.
`score.current` moves from `before` toward `projected` as suggestions stay in
and falls back as originals are kept. `research` and `letter` are null until
they exist.

Applications carried over from the desktop app have no base CV:
`application.legacy` is true, and `cv`, `files`, `rewrites` and `render`
answer `409 legacy_application`. `application.retailored_to` is the id of the
application made from it, or null.

| Method and path | Body | Response |
|---|---|---|
| `POST /v1/applications/{id}/tailor-again` | `{}` | `202 { application_id, job_id, progress }` for a new application from the saved posting; `200 { application_id }` when one was already made |

It uses the saved job text when it has at least 200 characters, else the saved
link. Errors: `409 already_tailored` for an application made in the web app,
`422 no_saved_posting` when there is neither, and the usual plan limit.

## Review

| Method and path | Body | Response |
|---|---|---|
| `GET /v1/applications/{id}/rewrites` | | `{ summary: { original, proposed, status, added } or null, rewrites: [...], score }` |
| `POST /v1/applications/{id}/rewrites/accept-all` | none | `{ accepted, score }`: every suggestion not looked at yet, the summary included, becomes accepted; ones kept or edited stay as decided. `accepted` is how many changed |
| `PATCH /v1/rewrites/{id}` | `{ action: "accept" }`, `{ action: "keep" }` or `{ action: "edit", text }` | `{ rewrite, score }` |
| `PATCH /v1/applications/{id}/summary` | same actions | `{ score }` |
| `POST /v1/applications/{id}/rescore` *verified* | none | `202 { job_id, cv_version_id }`; the brief's `score.rescored` fills in when done |

A rewrite is `{ id, bullet_id, section, original, rewrite, why, needs_number, added, status, final_text }`.
`added` lists what the rewrite claims that the CV does not (a skill, a
metric), as short phrases; it is empty when the rewrite only rephrases, and
the summary carries the same list. Show it so the candidate knows what to back
up. `needs_number: true` comes only from rewrites made before 2026-12-02 and
means a figure would make it stronger. `status` is `pending`, `accepted`,
`kept` or `edited`.

## Gaps

| Method and path | Body | Response |
|---|---|---|
| `GET /v1/applications/{id}/gaps` | | `{ gaps: [...] }` |
| `POST /v1/gaps/{id}/answer` *verified* | `{ have: true, text, entry: 0 }` or `{ have: false, text? }` | `{ gap, note? }` |
| `PATCH /v1/gaps/{id}` | `{ bullet: "accept" }` or `{ bullet: "discard" }` | `{ gap }` |

A gap is `{ id, requirement, importance, status, evidence, ask, answer, answer_text, suggested_bullet, bullet_status, target_entry }`.
`status` is `covered`, `partial` or `missing`; show `ask` as the question.
`entry` is the experience index the new bullet belongs to. When `have: true`
does not yield a usable bullet, `note` says what to add.

## Research and cover letter

| Method and path | Body | Response |
|---|---|---|
| `GET /v1/applications/{id}/research` | | `{ id, brief, sources, created_at }` |
| `POST /v1/applications/{id}/research/refresh` *verified* | none | same; runs inline (a few seconds) |
| `GET /v1/applications/{id}/cover-letters` | | newest letter; its `added` lists what it claims that the CV does not, as for rewrites |
| `POST /v1/applications/{id}/cover-letters/regenerate` *verified* | `{ tone: "direct" or "warm" or "formal" }`; without `tone`, the profile's `writing.letter_tone` | new letter; runs inline |
| `PATCH /v1/cover-letters/{id}` | `{ paragraphs: ["...", "..."] }` | updated letter |

`brief` is `{ overview, products, recent_news: [{ text, source }], culture, talking_points: [{ text, source }], why_them }`;
`source` is a 1-based index into `sources` (`[{ title, url, snippet, published }]`).
A letter is `{ id, application_id, body, doc, tone, r2_pdf_key, r2_docx_key, generated_at }`;
`doc.paragraphs` holds the body.

## CV preview, Download and Documents

| Method and path | Body | Response |
|---|---|---|
| `GET /v1/applications/{id}/cv` | | `{ doc, issues, paper_size }`: the decided CV as data, and what is worth checking before download |
| `POST /v1/applications/{id}/render` | `{ include_letter: true }` | `202 { cv_version_id, cv_job_id, letter_job_id }` |
| `GET /v1/applications/{id}/files` | | `{ cv: { pdf_url, docx_url, rendered_at, up_to_date }, letter: { pdf_url, docx_url }, expires_in_seconds }` |
| `GET /v1/documents?kind=cv` | `kind` is `all`, `cv` or `letter` | `{ documents: [...] }` |

File URLs are presigned and last ten minutes; fetch them fresh before showing a
download or share sheet. `up_to_date: false` means decisions changed since the
last render. The Page view is the PDF from `pdf_url`.

## Tracking (Did you apply, Jobs, Follow-up)

| Method and path | Body | Response |
|---|---|---|
| `POST /v1/applications/{id}/applied` | `{ reminder_days: 7 }` (1 to 30, or null for none) | `{ application_id, stage, reminder }` |
| `PATCH /v1/applications/{id}/stage` | `{ stage }`: `saved`, `applied`, `interviewing`, `offer`, `closed` | `{ application_id, stage }` |
| `GET /v1/applications?stage=applied` | | list of applications |
| `GET /v1/applications/stages` | | `{ stages: { saved: 2, applied: 5, ... } }` |
| `GET /v1/applications/board?limit=` | `limit` 1 to 500, default 500 | `[{ id, company, role, status, stage, submitted_at, created_at, updated_at, score }]`, newest change first; `score` is the match the workspace shows, null before the first score |
| `GET /v1/applications/{id}/follow-ups` | | `{ drafts: { email, linkedin }, reminder }` |
| `POST /v1/applications/{id}/follow-ups` *verified* | `{ channel: "email" or "linkedin" }` | `{ draft: { id, channel, subject, body, created_at } }` |
| `POST /v1/reminders/{id}/snooze` | `{ days }` (1 to 14) | `{ reminder }` |
| `POST /v1/reminders/{id}/done` | none | `{ reminder }` |

Drafts address the reader as `{name}` for the user to fill in. When a reminder
falls due, the server drafts the email follow-up and, if the user has follow-up
reminders on, emails them.

A reminder (from `applied` or `snooze`) is due `days` after today's date in the
user's `reminders.time_zone` (UTC when null), at `send_hour:00` local time; with
`skip_weekends`, a Saturday or Sunday moves to the Monday after.

## Home

`GET /v1/home`:

```json
{ "first_name": "Ada",
  "needs_you": [ { "type": "follow_up", "application_id": "...", "reminder_id": "...", "company": "Halcyon Health",
                   "role": "...", "due_at": "...", "text": "Follow up with Halcyon Health" } ],
  "this_week": [ { "at": "...", "kind": "applied", "application_id": "...", "company": "Halcyon Health", "text": "Applied to Halcyon Health" } ],
  "stats": { "applied_this_week": 1, "active": 3, "interviewing": 1 },
  "setup": { "cv": true, "check": false, "targets": false, "first_application": false,
             "hidden_until": null, "show": true } }
```

Card `type` is `follow_up`, `retry`, `review` (with `pending`) or `prepare`.

`setup` holds the four setup milestones, each read from the account's data:
a master CV exists, the CV check was confirmed, at least one target role, at
least one application. `show` is true while something is left and the card is
not hidden; `hidden_until` is set only while it is hidden.

| Method and path | Body | Response |
|---|---|---|
| `POST /v1/setup/cv-checked` | none | `204`; marks the "check what we read" milestone done (idempotent) |
| `POST /v1/setup/hide` | none | `204`; hides the setup card for 7 days on every device. It comes back after that if anything is left |

## Account (Settings)

| Method and path | Body | Response |
|---|---|---|
| `GET /v1/account/export` | | JSON file download of everything the user owns, with hour-long file links |
| `DELETE /v1/account` | `{ password }`, or `{ code }` when the account has no password | `204`; deletes every row and file, except that AI usage rows stay with no user so the platform's spend history and daily cap hold, clears the cookie, emails "account deleted". Wrong password `422 invalid_input` (`field: "password"`); wrong code `400 invalid_code` (`field: "code"`); expired or used up `410 code_expired`; files that cannot be removed `503 storage_unavailable`, and the account is left as it was |
| `POST /v1/account/delete-code` | none | `204`; emails a 6-digit delete code (30 minutes, 5 tries, separate from the sign-up code). `409 has_password` when the account has a password |
| `POST /v1/account/set-password-link` | none | `204`; emails the "Set a password" link to `/reset-password?token=`, which the reset endpoint completes. `409 has_password` |
| `POST /v1/account/google/disconnect` | none | `{ user }` with `google_connected: false`; emails a notice. `409 password_required` when the account has no password |

**Connect Google from Settings.** Send the browser to
`/v1/auth/google/start?next=/settings&link=1` while signed in. The callback
links that Google account to the signed-in user (its address may differ) and
lands on `/settings?google=connected`, `/settings?google=in_use` (the Google
account belongs to another user) or `/settings?google=error`; no new session
is made. Starting it signed out lands on `/settings?google=error`.

**Security emails** (always sent, no unsubscribe): sign-up code, delete code,
reset or set password, confirm new address, password changed or set, email
changed (to the old address), Google connected, Google disconnected, new
sign-in, account deleted. Times are in the user's `time_zone`, for example
`Mon 17 Nov, 09:14 (Lagos time)`, or UTC when unknown.

## Scheduled and triggered emails

- **Welcome** (once per account): when the address is confirmed, by code or
  link, or when a Google account is created.
- **First CV ready** (once per account): when the first tailoring run
  finishes, with the company, role and a link to the application.
- **Monday summary** (`notifications.weekly_summary`): on Monday at
  `send_hour` in the user's zone, at most once per local Monday, verified users
  only. Lists reminders due in the next 7 days, applications tailored but not
  sent, and applications at `applied` for 14 or more days with no stage change
  and no reminder waiting, with how many went out the week before. A week with
  none of the first three sends nothing.
- **Running low** (`notifications.running_low`): once per calendar month (UTC),
  when starting an application leaves 2 or fewer on a plan whose monthly limit
  is above 2.
- **New sign-in** (security, always): a password or Google sign-in from a
  browser (user agent) the account has not signed in from before, except the
  account's first device. Sign-up and reset links add the device silently.

## Email preferences (Unsubscribe page, no sign-in)

Optional emails (follow-up reminders, Monday summary, running low, product
news) carry the user's unsubscribe token: a footer link to
`APP_BASE_URL/unsubscribe?token=<t>&kind=<kind>` and the headers
`List-Unsubscribe: <APP_BASE_URL/v1/email/unsubscribe/one-click?token=<t>&kind=<kind>>`
and `List-Unsubscribe-Post: List-Unsubscribe=One-Click` (RFC 8058). Security
emails have neither. These routes need no session and no Origin, and are
limited per IP. `kind` is `follow_ups`, `weekly_summary`, `running_low` or
`product_news`.

| Method and path | Body | Response |
|---|---|---|
| `POST /v1/email/unsubscribe` | `{ token, kind }` | `{ kind, email }`, that kind off; `email` is masked like `ad***@gmail.com` |
| `POST /v1/email/resubscribe` | `{ token, kind }` | same shape, that kind back on (Undo) |
| `POST /v1/email/unsubscribe/one-click?token=&kind=` | form `List-Unsubscribe=One-Click` | `200`, empty body |

An unknown token is `404 not_found`; another `kind` is `400 invalid_kind` with
`field: "kind"`.

## Older endpoints

These predate the hosted app and stay for the data they hold. All are
user-scoped. The web app should prefer the endpoints above.

`/v1/events` (GET, POST), `/v1/applications` (POST creates a bare
application), `/v1/applications/{id}` (GET, PATCH), `/v1/applications/{id}/timeline`,
`/v1/applications/{id}/ats-score` (GET, POST), `/v1/cv-versions` (GET, POST),
`/v1/cv-versions/{id}` (GET), `/v1/cv-versions/{id}/render`,
`/v1/cover-letters/{id}/render`, `/v1/interviews` (GET, POST),
`/v1/interviews/{id}` (GET, PATCH), `/v1/blobs/presign-download`.

`POST /v1/applications` counts toward the monthly allowance like
`/v1/applications/start` (`422 plan_limit_reached`). `PATCH
/v1/interviews/{id}` ends the session only when `ended_at` is sent.

## Health

`GET /health` (no session): `{ status: "ok" or "degraded", postgres: { ok }, r2: { ok } }`.
