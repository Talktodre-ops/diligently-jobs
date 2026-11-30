-- Failed AI calls are recorded too: the ones the provider still bills
-- (a refusal, an answer cut off or not JSON) at their cost, the rest at zero.
-- Null means the call succeeded.
alter table ai_usage add column error text;
