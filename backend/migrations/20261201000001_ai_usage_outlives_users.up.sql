-- The ledger keeps what was spent after an account is deleted: the row loses
-- its user and stays, so the platform's history and the day's spend against
-- the cap do not shrink when someone leaves.
alter table ai_usage alter column user_id drop not null;
alter table ai_usage drop constraint ai_usage_user_id_fkey;
alter table ai_usage add constraint ai_usage_user_id_fkey
    foreign key (user_id) references users (id) on delete set null;
