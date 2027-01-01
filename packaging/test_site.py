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

    def test_pages_match_the_signed_off_tag(self):
        item = published(20)
        with tempfile.TemporaryDirectory() as output:
            root = Path(output)
            with self.assertRaises(ValueError):
                pages.render([item], root, "preview-1.0.0-19-345abcd")
            with contextlib.redirect_stdout(io.StringIO()):
                pages.render([item], root, item["tag_name"])
            for folder, lang in [(root, "ru"), (root / "en", "en")]:
                page = (folder / "index.html").read_text(encoding="utf-8")
                self.assertIn(f'<html lang="{lang}">', page)
                self.assertIn("Silqo Preview 20", page)
                self.assertIn("Silqo-setup-windows-x64.exe", page)
                self.assertNotIn("Vanilla-SilQ-HD/Axiom", page)
                for name in pages.SCREENS:
                    self.assertIn(f"{lang}-{name}.png", page)
            self.assertFalse(any(root.rglob("*.py")))


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--preview":
        pages.render([published(20)], Path(sys.argv[2]))
    else:
        unittest.main()
