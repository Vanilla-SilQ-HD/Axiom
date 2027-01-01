from unittest import TestCase
from unittest.mock import patch

import review_upstream as review


class UpstreamReview(TestCase):
    @patch.object(review, "candidates", return_value="ab1234500 change one\nab12345ff change two")
    def test_requires_an_unambiguous_upstream_commit(self, _):
        for value in ("ab12345", "main", "--all", "00ff00f", "ab123450~1"):
            with self.assertRaises(ValueError):
                review.resolve(value)
        self.assertEqual(review.resolve("AB123450"), "ab1234500")

    @patch.object(review, "git", return_value="src/app.rs")
    @patch("review_upstream.subprocess.run")
    def test_index_with_staged_changes_is_left_alone(self, run, git):
        with self.assertRaises(ValueError):
            review.check("ab1234500")
        git.assert_called_once_with("diff", "--cached", "--name-only", "HEAD")
        run.assert_not_called()

    @patch("builtins.print")
    @patch.object(review, "git", side_effect=["", "summary", "src/update.rs\nui/app.js"])
    @patch("review_upstream.subprocess.check_output", return_value=b"example")
    @patch("review_upstream.subprocess.run")
    def test_patch_is_only_checked(self, run, diff, git, output):
        run.return_value.returncode = 1
        self.assertEqual(review.check("ab1234500"), 1)
        run.assert_called_once_with(["git", "apply", "--cached", "--check", "-"], input=b"example")
        self.assertIn("ab1234500^", diff.call_args.args[0])
        self.assertEqual(output.call_count, 3)
