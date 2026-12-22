# AF-032: the counts that seed records with each snapshot and reset checks after a restore.
COUNTS_SQL = """select 'users_'||role::text, count(*) from users group by role
      union all select 'series', count(*) from rooms where course_id is not null
      union all select 'sessions', count(*) from sessions
      union all select 'seats', count(*) from enrollments where course_id is not null and status in ('pending','approved')
      union all select 'open_sheets', count(*) from sessions s where s.attendance_confirmed_at is null and s.status::text<>'cancelled' and s.scheduled_at + make_interval(mins => s.duration_minutes) <= {AT} and exists(select 1 from session_attendance a where a.session_id = s.id) and exists(select 1 from rooms r where r.id=s.room_id and r.course_id is not null)
      union all select 'courses', count(*) from courses
      union all select 'change_requests_'||status, count(*) from session_change_requests group by status
      union all select 'certificates_'||status, count(*) from certificates group by status
      union all select 'attendance_marks', count(*) from session_attendance where status is not null
      union all select 'recitations', count(*) from recitations
      union all select 'places', count(*) from places
      order by 1"""
