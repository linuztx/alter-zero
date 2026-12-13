"""Offline tests for scripts/idle_mem.py: python3 scripts/test_idle_mem.py."""
from pathlib import Path
import tempfile
import unittest


class IdleMemory(unittest.TestCase):
    def test_tree_totals_exclude_siblings_and_non_total_fields(self):
        import idle_mem
        with tempfile.TemporaryDirectory() as directory:
            proc = Path(directory)
            for pid in (2, 3, 4, 5):
                (proc / str(pid)).mkdir()
                (proc / str(pid) / 'smaps_rollup').write_text(
                    f'Rss: {pid * 10} kB\nPss: {pid} kB\nPss_File: 1 kB\n')
            self.assertEqual(idle_mem.sample(2, '4 3\n2 1\n3 2\n5 1', proc), (9, 90))

    def test_exited_helper_is_skipped_but_missing_root_fails(self):
        import idle_mem
        with tempfile.TemporaryDirectory() as directory:
            proc = Path(directory)
            (proc / "2").mkdir()
            (proc / "2/smaps_rollup").write_text("Rss: 10 kB\nPss: 5 kB\n")
            self.assertEqual(idle_mem.sample(2, "3 2", proc), (5, 10))
            with self.assertRaises(FileNotFoundError):
                idle_mem.sample(3, "3 2", proc)

    def test_trust_selector_is_not_a_prompt(self):
        import idle_mem
        self.assertFalse(idle_mem.ready('claude', '❯ 1. Yes, I trust this folder'))
        self.assertFalse(idle_mem.ready('codex', '› 1. Continue'))
        self.assertTrue(idle_mem.ready('claude', '❯\u00a0Try something\n───'))
        self.assertTrue(idle_mem.ready('codex', '› Ask anything\n? for shortcuts'))

    def test_medians_are_per_launch_and_per_metric(self):
        import idle_mem
        self.assertEqual(idle_mem.medians([(2, 40), (1, 30), (3, 20)]), (2, 30))


if __name__ == '__main__':
    unittest.main()
