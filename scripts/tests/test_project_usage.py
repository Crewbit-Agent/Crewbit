"""Upgrade and monetary isolation checks against the versioned migrations."""
from pathlib import Path
import sqlite3
import unittest


class ProjectUsage(unittest.TestCase):
    def test_upgrade_and_cost_isolation(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.execute("PRAGMA foreign_keys=ON")
        migrations = Path(__file__).resolve().parents[2] / "crates/crewbit-store/migrations"
        for sql in sorted(migrations.glob("*.sql")):
            if sql.name.startswith("0013_"):
                break
            db.executescript(sql.read_text())
        db.execute("""INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,
            max_attempts,created_at,updated_at,consumed_units)
            VALUES('job','key','fixture','{}','succeeded',1,1,2,97)""")
        db.executescript((migrations / "0013_project_usage.sql").read_text())

        def job():
            return db.execute("""SELECT checkpoint_units,consumed_units,cost_currency,updated_at
                FROM execution_jobs WHERE id='job'""").fetchone()

        self.assertEqual(job(), (97, None, None, 2))
        for project in ("a", "b"):
            db.execute("""INSERT INTO projects(id,slug,name,status,local_storage_state,
                storage_relpath,scm_state,created_at,updated_at)
                VALUES(:p,:p,:p,'active','ready',:p,'not_configured',1,1)""", {"p": project})
        db.execute("UPDATE execution_jobs SET project_id='a' WHERE id='job'")

        def receipt(key, cost, currency="USD", project="a"):
            db.execute("""INSERT INTO usage_events(provider,request_id,project_id,job_id,model,
                input_tokens,output_tokens,cost_micros,currency,pricing_source,occurred_at)
                VALUES('fixture',?,?,'job','test',3,4,?,?,'provider',1)""",
                       (key, project, cost, currency))

        with self.assertRaises(sqlite3.IntegrityError):
            receipt("x", 42, project="b")
        receipt("1", 0)
        self.assertEqual(job(), (97, 0, "USD", 2))
        receipt("2", 1234567)
        receipt("3", 1)
        with self.assertRaises(sqlite3.IntegrityError):
            receipt("3", 1)
        with self.assertRaises(sqlite3.IntegrityError):
            db.execute("UPDATE usage_events SET cost_micros=0")
        self.assertEqual(job(), (97, 1234568, "USD", 2))
        receipt("4", 99, "EUR")
        self.assertEqual(job(), (97, None, None, 2))
