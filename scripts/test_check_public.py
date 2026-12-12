"""The public-file check reads staged content, even after a local edit."""
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import check_public


class PublicIndexTest(unittest.TestCase):
    def test_staged_content(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            file = root / "note.txt"
            file.write_text("sk-" + "x" * 24)
            subprocess.run(["git", "add", file.name], cwd=root, check=True)
            file.write_text("safe")
            with patch.object(check_public, "ROOT", root):
                with self.assertRaisesRegex(SystemExit, "note.txt"):
                    check_public.main()
                subprocess.run(["git", "add", file.name], cwd=root, check=True)
                check_public.main()
