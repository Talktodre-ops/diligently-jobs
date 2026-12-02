---
date: 2026-12-02
status: accepted
tags: [ai, product, trust]
supersedes: 2026-11-30-suggestions-count-until-you-keep-the-original (its number rule only)
---

# Tailoring stretches to the job, and says what it added

## Context

Rewrites could only reword what the CV said, and code dropped any rewrite or
summary with a number absent from the CV and refused any letter with one.
The first runs in production showed the cost: a CV tailored to a job came
out with no rewrites at all, and a candidate whose CV did not name a
required skill got nothing that put it in front of a recruiter. Whether a
candidate has a skill the CV leaves out cannot be known from the CV.

For now every account belongs to a candidate the operator vetted, who is
expected to stand behind what goes out under their name.

## Decision

- Rewrites, the summary and the cover letter aim at the closest match to the
  job. They may add a skill or tool the job asks for, or a moderate metric
  that fits the role, its seniority and the size of the original work.
- They never change employers, titles, dates, degrees or certifications, and
  never invent a role. The letter never invents company facts, and never
  claims a requirement the candidate said they do not have.
- Each suggestion stores what it added (`added`): the model lists its own
  additions, and code adds any number absent from the sources that the
  model did not list. The app shows it as "Added to match the job", so the
  candidate knows what they will be asked about.
- Gap bullets still use only the candidate's own words.
- Unchanged: suggestions are in the tailored CV until the candidate keeps the
  original, so a download without a review carries the additions too; the
  download sheet's count of what was not looked at is the prompt to check.

## Why

A tailored CV that does not read as a match for the job does not get the
candidate through screening, and refusing to add anything left some runs
with no tailoring at all. Naming each addition keeps the candidate in
control of what they claim: they can keep the original or edit any line,
and they walk into an interview knowing what to back up.

## Rejected

- Keep the number rule: production showed it leaves CVs barely changed.
- Stretch without saying what was added: the candidate would find out in
  the interview.
- A per-account switch for stretching: every current account is vetted, so
  one behaviour for all is simpler until that changes.

## Revisit when

Signup opens beyond vetted candidates, or a candidate reports being caught
out by a claim the app added.
