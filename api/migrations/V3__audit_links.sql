-- Audit rows gain optional links so a requirement or assignment timeline can be
-- queried without scanning JSON payloads.

alter table audit_events add column requirement_id uuid;
alter table audit_events add column assignment_id uuid;

create index audit_events_requirement_idx on audit_events (requirement_id, created_at desc);
create index audit_events_assignment_idx on audit_events (assignment_id, created_at desc);
