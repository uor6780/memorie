"""An untouched project must fail the checks and a right answer must pass all of them. No chat."""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import jobs  # noqa: E402


def commit(project):
    for command in (["init", "-q"], ["add", "-A"], ["-c", "user.name=Fernway", "-c", "user.email=team@fernway.invalid", "commit", "-qm", "Start"]):
        subprocess.run(["git", *command], cwd=project, check=True)


class TasksTest(unittest.TestCase):
    def test_untouched_fails_and_reference_passes(self):
        for task in jobs.TASKS:
            with self.subTest(task), tempfile.TemporaryDirectory() as place:
                project = Path(place)
                jobs.plant(task, project)
                commit(project)
                self.assertTrue(jobs.suite(project), "the project's own tests do not give the faults away")
                before = jobs.check(task, project, [""], 0)
                self.assertGreaterEqual(sum(not ok for ok in before.values()), 5, before)
                answers = jobs.SOLVE[task](project)
                after = jobs.check(task, project, answers, 4)
                self.assertEqual([name for name, ok in after.items() if not ok], [])
                print(task, f"{sum(before.values())} of {len(before)} untouched, {len(after)} of {len(after)} solved")


if __name__ == "__main__":
    unittest.main()
