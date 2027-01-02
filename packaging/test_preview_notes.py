import unittest
from unittest.mock import call, patch

import preview_notes as notes


class PreviewNotes(unittest.TestCase):
    @patch.object(notes, "previews")
    def test_preview_50_and_idempotent_rebuilds(self, history):
        history.return_value = []
        self.assertEqual(notes.next_number("HEAD"), 50)
        history.return_value = [(11, "1.0.0", "previous")]
        self.assertEqual(notes.next_number("HEAD"), 50)
        history.return_value = [(15, "1.0.0", "new"), (11, "1.0.0", "old")]
        self.assertEqual(notes.next_number("new"), 15)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(20, "1.0.0", "bundle"), (15, "1.0.0", "new")]
        self.assertEqual(notes.next_number("bundle"), 20)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(25, "1.0.0", "latest"), (20, "1.0.0", "bundle")]
        self.assertEqual(notes.next_number("latest"), 25)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(30, "1.0.0", "bundle30"), (25, "1.0.0", "latest")]
        self.assertEqual(notes.next_number("bundle30"), 30)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(35, "1.0.0", "bundle35"), (30, "1.0.0", "bundle30")]
        self.assertEqual(notes.next_number("bundle35"), 35)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(40, "1.0.0", "bundle40"), (35, "1.0.0", "bundle35")]
        self.assertEqual(notes.next_number("bundle40"), 40)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(45, "1.0.0", "bundle45"), (40, "1.0.0", "bundle40")]
        self.assertEqual(notes.next_number("bundle45"), 45)
        self.assertEqual(notes.next_number("next"), 50)
        history.return_value = [(50, "1.0.0", "bundle50"), (45, "1.0.0", "bundle45")]
        self.assertEqual(notes.next_number("bundle50"), 50)
        self.assertEqual(notes.next_number("next"), 51)
        history.return_value = [(65535, "1.0.0", "full")]
        with self.assertRaises(ValueError):
            notes.next_number("HEAD")

    @patch.object(notes, "previews", return_value=[(11, "1.0.0", "previous")])
    @patch.object(notes, "changes", side_effect=[[("Обмен", "Sync")], [("Вкладки", "Tabs")]])
    def test_combined_release_follows_11(self, changes, history):
        data, body = notes.render("1.0.0", 15, "new")
        self.assertEqual(data, "1.0.0-beta.15\n15\tОбмен\nen\tSync\n11\tВкладки\nen\tTabs\n")
        self.assertIn("- Sync", body)
        self.assertNotIn("Tabs", body)
        self.assertIn(call("previous", "new"), changes.call_args_list)

    def test_titles_translations_and_technical_commits(self):
        message = (
            "CI: package\n\nSilqo-RU: Экран\tданных\nSilqo-EN: Data screen\n"
            "Silqo-RU: Новая вкладка\nSilqo-EN: New tab"
        )
        self.assertEqual(list(notes.entries(message)), [
            ("Экран данных", "Data screen"), ("Новая вкладка", "New tab")
        ])
        for subject in ("CI: build", "README: links", "Тесты для Linux", "Silqo 1.0.0"):
            self.assertEqual(list(notes.entries(subject)), [])
        self.assertEqual(list(notes.entries("Импорт\n\nSilqo-EN: Import")), [("Импорт", "Import")])

    @patch.object(notes, "git")
    def test_only_earlier_tags_matching_the_commit_are_accepted(self, git):
        git.side_effect = [
            "preview-1.0.0-8-aaaaaaa\npreview-1.0.0-9-bbbbbbb\n"
            "preview-1.0.0-5-ccccccc\npreview-test\n",
            "a" * 40 + "\n", "d" * 40 + "\n",
        ]
        self.assertEqual(list(notes.previews("HEAD", 9)), [(8, "1.0.0", "a" * 40)])

    @patch.object(notes, "git")
    def test_full_range_in_app_only_new_changes_on_github(self, git):
        git.side_effect = [
            "preview-0.8.5-7-aaaaaaa\npreview-1.0.0-8-bbbbbbb\n",
            "a" * 40, "b" * 40,
            "Вкладки\n\nSilqo-EN: Tabs\n\0CI: checks\0Кнопка\0Кнопка\0",
            "Импорт\n\nSilqo-EN: Import\n\0",
        ]
        data, body = notes.render("1.0.0", 9, "HEAD")
        self.assertEqual(data, "1.0.0-beta.9\n9\tВкладки\nen\tTabs\n9\tКнопка\n8\tИмпорт\nen\tImport\n")
        self.assertIn("- Tabs", body)
        self.assertNotIn("Import", body)
        self.assertNotIn("CI:", body)
        self.assertIn(call("log", "--no-merges", "-z", "--format=%B", "b" * 40 + "..HEAD"), git.call_args_list)

    @patch.object(notes, "git", side_effect=["", ""])
    def test_initial_build_or_rebuild(self, git):
        data, body = notes.render("1.0.0", 8, "HEAD")
        self.assertIn("8\tСборка", data)
        self.assertIn("No user-facing changes", body)
        self.assertIn("-1", git.call_args.args)

    def test_markdown_is_plain_text(self):
        value = notes.markdown("@team #7 <tag> [link](https://example.org)")
        self.assertTrue(value.startswith("&#64;team &#35;7 &lt;tag&gt;"))
        for raw in ("@team", " #7", "<tag>", "[link]"):
            self.assertNotIn(raw, value)
