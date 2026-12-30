import unittest
from unittest.mock import call, patch

import preview_notes as notes


class PreviewNotes(unittest.TestCase):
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
        for raw in ("@team", " #7", "<tag>", "[link]"):
            self.assertNotIn(raw, value)
