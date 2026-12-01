delete from ai_usage where user_id is null;
alter table ai_usage drop constraint ai_usage_user_id_fkey;
alter table ai_usage add constraint ai_usage_user_id_fkey
    foreign key (user_id) references users (id) on delete cascade;
alter table ai_usage alter column user_id set not null;
