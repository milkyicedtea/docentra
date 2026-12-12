# Version Control Commit Message Guidelines

- When making changes, always create a new branch with a descriptive name that reflects the
  purpose of the changes. For example, if you are fixing a bug in the assignment waiver flow,
  you might name your branch `fix/assignment-waiver`.
- Always use conventional commit message formats. Examples for this project:
  - `feat: add assignment reminders`
  - `feat(submissions): reject oversized uploads`
  - `feat(web): add pagination to the review queue`
  - `fix: resolve duplicate audit entries`
  - `fix(auth): correct session cookie expiry`
  - `docs: document SSE event kinds`
  - `style: apply biome formatting`
  - `refactor: extract permission checks`
  - `test: cover expired assignment transitions`
  - `chore: bump sveltekit`
- Commit messages should be very concise steps, providing a clear but short summary and a
  readable description of the changes made.
- To avoid unwanted mess in version control, even when directly asked to push, ALWAYS ask the
  user to manually type the commands out. You can provide the commands, but don't execute them.
