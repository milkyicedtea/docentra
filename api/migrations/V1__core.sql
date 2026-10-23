-- Core schema. Single tenant: one instance owns one database.

create table users (
    id uuid primary key,
    email text not null,
    password_hash text not null,
    display_name text not null,
    is_owner boolean not null default false,
    is_external boolean not null default false,
    disabled_at timestamptz,
    created_at timestamptz not null default now()
);
create unique index users_email_lower_key on users (lower(email));

create table permissions (
    key text primary key
);

insert into permissions (key) values
    ('requirement.manage'),
    ('assignment.manage'),
    ('assignment.waive'),
    ('submission.review'),
    ('user.manage'),
    ('role.manage'),
    ('audit.read');

create table roles (
    id uuid primary key,
    name text not null,
    rank int not null unique check (rank >= 0),
    is_default boolean not null default false,
    created_at timestamptz not null default now()
);
create unique index roles_name_lower_key on roles (lower(name));
create unique index roles_one_default on roles (is_default) where is_default;

create table role_permissions (
    role_id uuid not null references roles(id) on delete cascade,
    permission text not null references permissions(key),
    allow boolean not null,
    primary key (role_id, permission)
);

create table user_roles (
    user_id uuid not null references users(id) on delete cascade,
    role_id uuid not null references roles(id) on delete cascade,
    primary key (user_id, role_id)
);
create index user_roles_role_idx on user_roles (role_id);

create table sessions (
    id uuid primary key,
    user_id uuid not null references users(id) on delete cascade,
    token_hash bytea not null unique,
    created_at timestamptz not null default now(),
    last_used_at timestamptz not null default now(),
    expires_at timestamptz not null,
    revoked_at timestamptz
);
create index sessions_user_idx on sessions (user_id);

create table requirements (
    id uuid primary key,
    title text not null,
    description text,
    validity_days int check (validity_days > 0),
    created_by uuid not null references users(id),
    archived_at timestamptz,
    created_at timestamptz not null default now()
);

create table assignments (
    id uuid primary key,
    requirement_id uuid not null references requirements(id) on delete restrict,
    due_at timestamptz,
    created_by uuid not null references users(id),
    created_at timestamptz not null default now(),
    unique (id, requirement_id)
);

-- One row per person the assignment applies to. The assignment itself is a
-- distribution of a requirement; the target carries the person's state.
create table assignment_targets (
    id uuid primary key,
    assignment_id uuid not null,
    requirement_id uuid not null,
    user_id uuid not null references users(id) on delete cascade,
    status text not null default 'pending'
        check (status in ('pending','submitted','in_review','approved','rejected','expired','waived','cancelled')),
    expires_at timestamptz,
    waive_reason text,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    unique (assignment_id, user_id),
    foreign key (assignment_id, requirement_id)
        references assignments (id, requirement_id) on delete cascade,
    constraint waived_needs_reason check (status <> 'waived' or waive_reason is not null)
);
create index assignment_targets_user_status_idx on assignment_targets (user_id, status);
create index assignment_targets_assignment_idx on assignment_targets (assignment_id);
create unique index assignment_targets_active_uniq
    on assignment_targets (requirement_id, user_id)
    where status not in ('cancelled','expired','waived');

create table submissions (
    id uuid primary key,
    assignment_id uuid not null,
    assignee_user_id uuid not null,
    status text not null default 'draft'
        check (status in ('draft','pending_review','approved','rejected','superseded')),
    note text,
    submitted_at timestamptz,
    decided_by uuid references users(id),
    decided_at timestamptz,
    decision_reason text,
    created_at timestamptz not null default now(),
    foreign key (assignment_id, assignee_user_id)
        references assignment_targets (assignment_id, user_id) on delete cascade
);
create index submissions_assignment_idx on submissions (assignment_id, created_at desc);
create index submissions_review_idx on submissions (status, created_at desc);
create unique index submissions_one_active
    on submissions (assignment_id, assignee_user_id)
    where status in ('draft','pending_review');

create table submission_files (
    id uuid primary key,
    submission_id uuid not null references submissions(id) on delete cascade,
    storage_key text not null unique,
    original_filename text not null,
    content_type text not null,
    size_bytes bigint not null check (size_bytes > 0),
    sha256 bytea,
    uploaded_at timestamptz,
    created_at timestamptz not null default now()
);
create index submission_files_submission_idx on submission_files (submission_id);

create table audit_events (
    id bigserial primary key,
    actor_user_id uuid references users(id),
    entity_type text not null,
    entity_id uuid not null,
    action text not null,
    data jsonb not null default '{}'::jsonb,
    created_at timestamptz not null default now()
);
create index audit_events_entity_idx on audit_events (entity_type, entity_id, created_at desc);
