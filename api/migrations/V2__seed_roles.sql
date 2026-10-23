-- System roles. Lower rank = higher authority. Contractors have no explicit
-- permissions: absence of a role_permissions row is "no opinion", and with no
-- other role the default is deny.

insert into roles (id, name, rank, is_default) values
    ('00000000-0000-4000-8000-000000000001', 'Administrator', 0, false),
    ('00000000-0000-4000-8000-000000000002', 'Reviewer', 10, false),
    ('00000000-0000-4000-8000-000000000003', 'Contractor', 50, true);

insert into role_permissions (role_id, permission, allow)
select '00000000-0000-4000-8000-000000000001', key, true from permissions;

insert into role_permissions (role_id, permission, allow) values
    ('00000000-0000-4000-8000-000000000002', 'submission.review', true),
    ('00000000-0000-4000-8000-000000000002', 'audit.read', true);
