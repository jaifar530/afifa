-- AF-031: the platform staff role.
-- Re-runnable. Rollback before starting an older backend:
-- UPDATE users SET role = 'teacher' WHERE role = 'platform_staff';
ALTER TYPE user_role ADD VALUE IF NOT EXISTS 'platform_staff';
