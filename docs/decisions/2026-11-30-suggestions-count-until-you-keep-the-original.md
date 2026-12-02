---
date: 2026-11-30
status: accepted
tags: [ai, product, trust]
supersedes: 2026-11-12-nothing-reaches-the-cv-without-a-decision (its first bullet only)
---

# Suggestions count until you keep the original

## Context

[[2026-11-12-nothing-reaches-the-cv-without-a-decision]] said the tailored
CV is the master CV plus accepted decisions only, and that pending proposals
change nothing. In use that meant a person who tailored a CV and downloaded
it straight away got their untouched master CV: the tailoring they waited
for was not in the file. On a phone, where the flow is tailor, glance,
download, that was most people.

Commit b7829c6 (2026-11-20) changed the code to the rule below, and the
README and the earlier record were not updated with it. A review on
2026-11-30 found the three disagreeing.

## Decision

- Suggested rewrites and the suggested summary are in the tailored CV, its
  files and its score until the user keeps the original. "Not looked at
  yet" is a state of its own, shown on every such change, and the download
  sheet says how many there are with a link to look them over.
- Gap bullets stay opt-in: a bullet for a requirement the CV does not show
  joins only when the user adds it, because it is new content, not a
  rewording of something the user wrote.
- The master CV is never changed by tailoring.
- Unchanged from the earlier record: generated text may not contain a
  number absent from its sources, checked in code after the model answers.
  That check applies to every suggestion, looked at or not. (Superseded on
  2026-12-02 by [[2026-12-02-tailoring-stretches-to-the-job]]: suggestions
  may now add claims, and each lists what it added.)

## Why

A rewrite rewords what the user already wrote, under the number rule, so the
worst unreviewed outcome is phrasing the user would not have chosen, not an
invented claim. Leaving it out costs every person who downloads without
reviewing the whole point of tailoring. Gap bullets are different in kind:
they add a claim, so they need a yes.

## Rejected

- Nothing until accepted (the earlier rule): downloads without a review
  carried no tailoring at all.
- Blocking download until every suggestion is reviewed: too much friction
  on a phone, and it punishes the person who trusts the rewrites.
- Gap bullets in by default: they add claims the user never made.

## Revisit when

People say a downloaded CV contained wording they did not expect, or most
downloads happen with many suggestions not looked at; then consider a
one-screen review step before the first download.
