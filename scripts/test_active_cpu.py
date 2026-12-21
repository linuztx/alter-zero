"""Offline tests for scripts/active_cpu.py. See docs/performance/startup.md."""
from contextlib import nullcontext
from io import StringIO
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import active_cpu


class ActiveCpu(unittest.TestCase):
    def test_stamp_precedes_exec_and_preserves_command(self):
        with tempfile.TemporaryDirectory() as directory:
            stamp = Path(directory) / 'start time'
            command = active_cpu.timed_command(sys.executable, stamp)
            probe = 'import time; print(time.monotonic_ns())'
            end = int(subprocess.check_output(command + ['-c', probe]))
            self.assertLessEqual(int(stamp.read_text()), end)

    def test_only_the_expected_composer_can_confirm_input(self):
        for tool, row in [('az', '❯ zqx'), ('claude', '❯\u00a0zqx'),
                          ('codex', '› zqx'), ('opencode', '   ┃  zqx')]:
            self.assertTrue(active_cpu.shows(tool, row, 'zqx'))
            self.assertFalse(active_cpu.shows(tool, row + 'x', 'zqx'))
            self.assertFalse(active_cpu.shows(tool, 'title zqx\n❯ 1. Continue', 'zqx'))
        self.assertFalse(active_cpu.shows('codex', '› c', ''))
        self.assertTrue(active_cpu.shows('codex', '› Ask anything\n? for shortcuts', ''))

    @patch('sys.stderr', StringIO())
    def test_startup_ends_at_echo_before_clearing_and_settling(self):
        pane = nullcontext((['tmux'], 42, Path('scope')))
        with patch('idle_mem.prompt', return_value=pane) as prompt, \
                patch('idle_mem.screen', side_effect=['❯', '❯ zqx', '❯\n? shortcuts']), \
                patch('pathlib.Path.read_text', return_value='1000000'), \
                patch('time.monotonic_ns', return_value=26_000_000), \
                patch('time.sleep') as sleep, patch('subprocess.run') as run, \
                patch('active_cpu.edit', return_value=2.25):
            self.assertEqual(active_cpu.launch('az'), (25, 2.25))
            self.assertEqual(prompt.call_args.kwargs['poll'], 0.005)
            self.assertEqual([call.args[0][1:] for call in run.call_args_list],
                             [['send-keys', '-l', 'zqx'], ['send-keys', '-N', '3', 'BSpace']])
            sleep.assert_called_with(8)

    def test_failed_echo_cannot_be_timed_as_a_ready_prompt(self):
        with patch('idle_mem.screen', return_value='❯ 1. Yes, I trust this folder'), \
                patch('time.monotonic', side_effect=[0, 10]):
            with self.assertRaisesRegex(RuntimeError, 'claude'):
                active_cpu.wait_for_draft('claude', ['tmux'], 'zqx')

    def test_edit_replays_three_verified_cycles_without_submitting(self):
        readings = [(0, 200_000), (13_200_000_000, 332_000)]
        with patch('idle_mem.cpu_reading', side_effect=readings), \
                patch('time.monotonic', return_value=0), patch('time.sleep') as sleep, \
                patch('subprocess.run') as run, patch('sys.stderr', StringIO()), \
                patch('active_cpu.wait_for_draft') as verify:
            self.assertEqual(active_cpu.edit('az', ['tmux'], Path('scope')), 1)
        cycle = [['send-keys', '-l', c] for c in 'check the changes']
        cycle += [['set-buffer', '--', ' for bugs', ';', 'paste-buffer', '-dp']]
        cycle += [['send-keys', 'BSpace']] * 26
        self.assertEqual([call.args[0][1:] for call in run.call_args_list], cycle * 3)
        self.assertAlmostEqual(sleep.call_args.args[0], 13.2)
        self.assertEqual([call.args[-1] for call in verify.call_args_list],
                         [''] + ['check the changes', 'check the changes for bugs', ''] * 3)

    def test_a_stall_cannot_turn_the_remaining_keys_into_a_burst(self):
        with patch('active_cpu.wait_for_draft'), \
                patch('idle_mem.cpu_reading', side_effect=[(0, 0), (1, 0)]), \
                patch('time.monotonic', side_effect=[0] + [0.45] * 132), \
                patch('time.sleep'), patch('sys.stderr', StringIO()), \
                patch('subprocess.run') as run:
            with self.assertRaisesRegex(RuntimeError, 'cadence'):
                active_cpu.edit('az', ['tmux'], Path('scope'))
        run.assert_called_once()

    def test_report_uses_independent_medians_across_rounds(self):
        with patch('idle_mem.TOOLS', {'az': 'Alter Zero'}), \
                patch('idle_mem.cpu_supported', return_value=True), \
                patch('subprocess.check_output', return_value='v1'), \
                patch('active_cpu.launch', side_effect=[(36, 2), (10, 6), (21, 7)]), \
                patch('sys.stderr', StringIO()), patch('sys.stdout', new_callable=StringIO) as table:
            active_cpu.main([])
        self.assertIn('| Alter Zero | `az` | v1 | 21 ms | 6.000% |', table.getvalue())


if __name__ == '__main__':
    unittest.main()
