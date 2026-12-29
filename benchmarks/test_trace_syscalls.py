import unittest

from trace_syscalls import analyze, manager_labels


class SyscallTraceTests(unittest.TestCase):
    def test_manager_labels_accept_build_and_init_comparisons(self):
        self.assertEqual(
            manager_labels({"pair": 1, "candidate": {}, "reference": {}}),
            ("candidate", "reference"),
        )
        self.assertEqual(
            manager_labels({"pair": 1, "rynit": {}, "dinit": {}}),
            ("rynit", "dinit"),
        )

    def test_only_complete_pid_one_syscalls_in_the_ready_interval_are_counted(self):
        serial = "RYNIT_COMPARE_READY manager=rynit entry_ns=1000000000 ready_ns=2000000000 pid1_rss_kib=1\n"
        trace = """RYNIT_TRACE_LOSS=0
 rynit-1 [001] ..... 0.999999: sys_enter: NR 1 (0)
 rynit-1 [001] ..... 1.000001: sys_exit: NR 1 = 0
 rynit-1 [001] ..... 1.100000: sys_enter: NR 0 (0)
 worker-2 [001] ..... 1.100001: sys_enter: NR 9 (0)
 rynit-1 [002] ..... 1.100003: sys_exit: NR 0 = 1
 rynit-1 [002] ..... 1.999999: sys_enter: NR 281 (0)
 rynit-1 [002] ..... 2.000001: sys_exit: NR 281 = 0
RYNIT_TRACE_COMPLETE
"""
        result = analyze(trace, serial)
        self.assertEqual(result["calls"], {0: 1})
        self.assertEqual(result["elapsed_ns"], {0: 3000})
        self.assertEqual(result["unmatched_events"], 2)

    def test_incomplete_trace_is_rejected(self):
        with self.assertRaises(ValueError):
            analyze("RYNIT_TRACE_LOSS=0\n", "")

    def test_interval_split_uses_first_successful_exec_return(self):
        serial = "RYNIT_COMPARE_READY manager=rynit entry_ns=1000000000 ready_ns=2000000000 pid1_rss_kib=1"
        trace = """RYNIT_TRACE_LOSS=0
 bootstrap-1 [000] ..... 1.100000: sys_enter: NR 59 (0)
 bootstrap-1 [000] ..... 1.101000: sys_exit: NR 59 = -2
 bootstrap-1 [000] ..... 1.200000: sys_enter: NR 59 (0)
 rynit-1 [001] ..... 1.202000: sys_exit: NR 59 = 0
RYNIT_TRACE_COMPLETE
"""
        result = analyze(trace, serial)
        self.assertEqual(result["entry_to_first_exec_return_ns"], 202_000_000)
        self.assertEqual(result["first_exec_return_to_ready_ns"], 798_000_000)

    def test_exec_status_signature_requires_expected_length_flags_and_eof(self):
        serial = "RYNIT_COMPARE_READY manager=rynit entry_ns=1000000000 ready_ns=2000000000 pid1_rss_kib=1\n"
        trace = """RYNIT_TRACE_LOSS=0
 rynit-1 [000] ..... 1.100000: sys_enter: NR 45 (f, 123, 8, 0, 0, 0)
 rynit-1 [000] ..... 1.103000: sys_exit: NR 45 = 0
 rynit-1 [000] ..... 1.104000: sys_enter: NR 45 (f, 123, 20, 20, 0, 0)
 rynit-1 [000] ..... 1.105000: sys_exit: NR 45 = 7
 rynit-1 [000] ..... 1.106000: sys_enter: NR 45 (f, 123, 8, 0, 0, 0)
 rynit-1 [000] ..... 1.107000: sys_exit: NR 45 = 8
RYNIT_TRACE_COMPLETE
"""
        result = analyze(trace, serial)
        self.assertEqual(result["calls"], {45: 3})
        self.assertEqual(result["exec_status_recv_candidates"], 1)
        self.assertEqual(result["exec_status_recv_candidate_ns"], 3_000_000)


if __name__ == "__main__":
    unittest.main()
