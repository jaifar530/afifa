-- AF-019 phase 4: the supervisor role, study section 7.
-- A new enum value cannot be used in the transaction that adds it, and SQLx
-- runs each file in one transaction, so this file holds only this statement.
-- Re-runnable. Rollback before starting an older backend:
-- UPDATE users SET role = 'teacher' WHERE role = 'supervisor';
ALTER TYPE user_role ADD VALUE IF NOT EXISTS 'supervisor';
