-- Tailoring may now add claims the CV does not make, to match the job. Each
-- suggestion keeps a short list of what it added, so the candidate sees what
-- they will need to back up.
alter table tailored_bullets add column added text[] not null default '{}';
alter table applications add column summary_added text[] not null default '{}';
alter table cover_letters add column added text[] not null default '{}';
