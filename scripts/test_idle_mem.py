"""Offline tests for scripts/idle_mem.py: python3 scripts/test_idle_mem.py."""
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import idle_mem


class IdleCpu(unittest.TestCase):
    @patch('idle_mem.subprocess.run')
    @patch('idle_mem.subprocess.check_output', side_effect=['42', '', '❯\n? shortcuts'])
    @patch('idle_mem.time.sleep')
    def test_prompt_can_run_a_timed_launcher_before_the_idle_settle(self, sleep, output, run):
        with idle_mem.prompt('az', False, command=['/test path/run', 'az'], poll=0.005) as pane:
            tmux, root, scope = pane
            self.assertEqual((root, scope), (42, None))
            self.assertEqual(output.call_args_list[0].args[0][-1], "exec '/test path/run' az")
            sleep.assert_called_once_with(0.005)
            run.assert_not_called()
        self.assertEqual(run.call_args.args[0], tmux + ['kill-server'])

    def test_only_the_pane_private_scope_can_supply_cpu_time(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            (base / '42').mkdir()
            membership = base / '42/cgroup'
            membership.write_text('0::/user.slice/probe.scope\n')
            self.assertEqual(idle_mem.cpu_scope(42, 'probe.scope', base, base),
                             base / 'user.slice/probe.scope')
            membership.write_text('0::/user.slice/terminal.scope\n')
            with self.assertRaises(RuntimeError):
                idle_mem.cpu_scope(42, 'probe.scope', base, base)

    def test_scope_total_over_actual_elapsed_time_can_exceed_one_core(self):
        with tempfile.TemporaryDirectory() as directory:
            scope = Path(directory)
            stat = scope / 'cpu.stat'
            with patch('time.monotonic_ns', side_effect=[1_000_000_000, 3_000_000_000]):
                stat.write_text('usage_usec 7000000\nuser_usec 1000000\nsystem_usec 6000000\n')
                start = idle_mem.cpu_reading(scope)
                stat.write_text('user_usec 3500000\nusage_usec 9500000\nsystem_usec 6000000\n')
                end = idle_mem.cpu_reading(scope)
            self.assertEqual(idle_mem.cpu_percent(start, end), 125)
            self.assertEqual(idle_mem.cpu_percent(start, (end[0], start[1])), 0)
            with self.assertRaises(ValueError):
                idle_mem.cpu_percent(start, (end[0], 0))
            with self.assertRaises(ValueError):
                idle_mem.cpu_percent(start, start)

    @patch('sys.stderr', StringIO())
    @patch('idle_mem.subprocess.check_output', return_value='42 1')
    @patch('idle_mem.time.sleep')
    @patch('idle_mem.cpu_reading')
    @patch('idle_mem.sample', return_value=(2, 4))
    def test_cpu_window_keeps_checking_the_prompt_after_ram_samples(
            self, sample, reading, sleep, processes):
        at_prompt = Mock(return_value=True)
        reading.side_effect = [(0, 500), (30_000_000_000, 30_500)]
        self.assertEqual(idle_mem.measure('codex', 42, at_prompt, Path('scope')), (2, 4, 0.1))
        self.assertEqual(sample.call_count, 5)
        self.assertEqual(sleep.call_count, 30)
        self.assertEqual(at_prompt.call_count, 31)

        at_prompt.side_effect = [True] * 5 + [False]
        reading.side_effect = [(0, 500)]
        with self.assertRaisesRegex(RuntimeError, 'lost prompt'):
            idle_mem.measure('codex', 42, at_prompt, Path('scope'))

    @patch('idle_mem.time.sleep', lambda seconds: None)
    @patch('idle_mem.subprocess.run')
    @patch('idle_mem.subprocess.check_output')
    @patch('idle_mem.cpu_scope')
    @patch('idle_mem.measure')
    def test_stop_the_private_scope_even_if_sampling_fails(self, measure, scope, output, run):
        prompt = '› Ask anything\n? for shortcuts'
        output.side_effect = lambda cmd, **kw: '42' if 'new-session' in cmd else prompt
        run.return_value.returncode = 0
        measure.side_effect = RuntimeError('lost prompt')
        with self.assertRaisesRegex(RuntimeError, 'lost prompt'):
            idle_mem.launch('codex', cpu=True)
        unit = scope.call_args.args[1]
        self.assertIn(f'--unit={unit}', output.call_args_list[0].args[0][-1])
        self.assertIn('kill-server', run.call_args_list[0].args[0])
        self.assertEqual(run.call_args.args[0], ['systemctl', '--user', 'stop', unit])

        # A leftover helper could affect the next agent's readings.
        measure.side_effect = None
        run.return_value.returncode = 1
        scope.return_value.exists.return_value = True
        with self.assertRaisesRegex(RuntimeError, 'stop'):
            idle_mem.launch('codex', cpu=True)

    @patch('idle_mem.subprocess.check_output', return_value='v1')
    @patch('idle_mem.launch', return_value=(1, 2, 0))
    @patch('shutil.which', return_value=None)
    def test_missing_systemd_fails_before_running_any_cli(self, which, launch, output):
        with patch('sys.stderr', new_callable=StringIO) as error:
            with self.assertRaises(SystemExit):
                idle_mem.main(['--cpu'])
        self.assertIn('systemd', error.getvalue())
        output.assert_not_called()
        launch.assert_not_called()

    @patch('idle_mem.TOOLS', {'az': 'Alter Zero'})
    @patch('idle_mem.cpu_supported', lambda: True)
    @patch('idle_mem.subprocess.check_output', return_value='v1')
    @patch('idle_mem.launch')
    @patch('sys.stderr', new_callable=StringIO)
    def test_cpu_column_uses_launch_median_and_is_opt_in(self, stderr, launch, version):
        launch.side_effect = [(1024, 3072, 0.5), (3072, 4096, 0.01), (2048, 2048, 2.3)]
        with patch('sys.stdout', new_callable=StringIO) as combined:
            idle_mem.main(['--cpu'])
        self.assertIn('| 2.00 | 3.00 | 0.500% |', combined.getvalue())
        launch.side_effect = [(1024, 2048)] * 3
        with patch('sys.stdout', new_callable=StringIO) as memory:
            idle_mem.main([])
        self.assertNotIn('CPU', memory.getvalue())
        self.assertTrue(memory.getvalue().endswith('| 1.00 | 2.00 |\n'))


class IdleMemory(unittest.TestCase):
    def test_tree_totals_exclude_siblings_and_non_total_fields(self):
        with tempfile.TemporaryDirectory() as directory:
            proc = Path(directory)
            for pid in (2, 3, 4, 5):
                (proc / str(pid)).mkdir()
                (proc / str(pid) / 'smaps_rollup').write_text(
                    f'Rss: {pid * 10} kB\nPss: {pid} kB\nPss_File: 1 kB\n')
            self.assertEqual(idle_mem.sample(2, '4 3\n2 1\n3 2\n5 1', proc), (9, 90))

    def test_exited_helper_is_skipped_but_missing_root_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            proc = Path(directory)
            (proc / "2").mkdir()
            (proc / "2/smaps_rollup").write_text("Rss: 10 kB\nPss: 5 kB\n")
            self.assertEqual(idle_mem.sample(2, "3 2", proc), (5, 10))
            with self.assertRaises(FileNotFoundError):
                idle_mem.sample(3, "3 2", proc)

    def test_trust_selector_is_not_a_prompt(self):
        self.assertFalse(idle_mem.ready('claude', '❯ 1. Yes, I trust this folder'))
        self.assertFalse(idle_mem.ready('codex', '› 1. Continue'))
        self.assertTrue(idle_mem.ready('claude', '❯\u00a0Try something\n───'))
        self.assertTrue(idle_mem.ready('codex', '› Ask anything\n? for shortcuts'))

    def test_medians_are_per_launch_and_per_metric(self):
        self.assertEqual(idle_mem.medians([(2, 40), (1, 30), (3, 20)]), (2, 30))


if __name__ == '__main__':
    unittest.main()
