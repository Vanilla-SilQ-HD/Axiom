import contextlib
import io
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parent / "site"))
import build as pages


def published(number):
    return dict(tag_name=f"preview-1.0.0-{number}-345abcd", draft=False, prerelease=True,
                assets=[dict(name=name, state="uploaded", size=12582912)
                        for name in pages.FILES.values()])


class SilqoSite(unittest.TestCase):
    def test_only_complete_previews(self):
        full, broken, hidden = map(published, (20, 21, 22))
        hidden["draft"] = True
        broken["assets"][0]["size"] = 0
        self.assertEqual(pages.select_release([hidden, broken, full])[0], 20)
        broken["tag_name"] = "preview-1.0.0-23-345abcd/foreign"
        with self.assertRaises(ValueError):
            pages.select_release([hidden, broken])

    def test_release_history_is_localized_and_escaped(self):
        current, previous, draft, future = map(published, (25, 20, 24, 26))
        draft["draft"] = True
        for item in (current, previous, draft, future):
            item["body"] = ("### Что нового\r\n\r\n- Поиск &#64;задачи\r\n\r\n### What’s new\n\n"
                            "- Search <script>bad</script> &amp; text\n- Ctrl+Shift+P\n\n"
                            "Untrusted title\n- other text")
        items = [draft, future, previous, current]
        ru = pages.changelog(items, 25, "ru", "Релиз")
        en = pages.changelog(items, 25, "en", "Release")
        self.assertIn("Поиск @задачи", ru)
        self.assertNotIn("Поиск", en)
        self.assertIn("Search &lt;script&gt;bad&lt;/script&gt; &amp; text", en)
        self.assertNotIn("<script>", en)
        self.assertNotIn("other text", en)
        self.assertEqual(en.count("<details open>"), 1)
        self.assertEqual(en.count("<details"), 2)
        self.assertLess(en.index("Preview 25"), en.index("Preview 20"))
        self.assertIn("releases/tag/preview-1.0.0-25-345abcd", en)
        self.assertEqual(pages.release_notes(None, "en"), [])

    def test_pages_match_the_signed_off_tag(self):
        item = published(50)
        item["assets"][0]["digest"] = "sha256:" + "f0" * 32
        item["assets"][1]["digest"] = "sha256:<script>bad</script>"
        with tempfile.TemporaryDirectory() as output:
            root = Path(output)
            with self.assertRaises(ValueError):
                pages.render([item], root, "preview-1.0.0-19-345abcd")
            with contextlib.redirect_stdout(io.StringIO()):
                pages.render([item], root, item["tag_name"])
            for folder, lang in [(root, "ru"), (root / "en", "en")]:
                page = (folder / "index.html").read_text(encoding="utf-8")
                self.assertIn(f'<html lang="{lang}">', page)
                self.assertIn("Silqo Preview 50", page)
                self.assertIn("Settings → Features" if lang == "en" else "Настройки → Возможности", page)
                for preset in ("Lite", "Standard", "Pro"):
                    self.assertIn(preset, page)
                base = "../" if lang == "en" else "./"
                self.assertIn(f'data-screen="{base}{lang}-modes.png"', page)
                self.assertIn("Sync 5.0", page)
                self.assertNotIn("Sync 4.0", page)
                self.assertIn("@tasks" if lang == "en" else "@задачи", page)
                self.assertIn("Silqo-setup-windows-x64.exe", page)
                self.assertNotIn("Vanilla-SilQ-HD/Axiom", page)
                self.assertIn('downloads/"', page)
                files = (folder / "downloads" / "index.html").read_text(encoding="utf-8")
                self.assertIn(f'<html lang="{lang}">', files)
                suffix = "" if lang == "ru" else "en/"
                self.assertIn(f'rel="canonical" href="{pages.WEBSITE}{suffix}downloads/"', files)
                self.assertIn("f0" * 32, files)
                self.assertNotIn("<script>bad", files)
                for name in pages.FILES.values():
                    self.assertIn(f'/releases/download/{item["tag_name"]}/{name}', files)
                for name in pages.SCREENS:
                    self.assertIn(f"{lang}-{name}.png", page)
            self.assertFalse(any(root.rglob("*.py")))


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--preview":
        pages.render([published(50)], Path(sys.argv[2]))
    else:
        unittest.main()
