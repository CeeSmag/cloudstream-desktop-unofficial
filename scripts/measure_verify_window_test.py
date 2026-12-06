"""Unit tests for Linux /proc measurement helpers in scripts/measure_verify_window.py."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure_verify_window as mvw  # noqa: E402
import memwatch as mw  # noqa: E402


class MeasureVerifyWindowTests(unittest.TestCase):
    def test_summarize_linux_snapshot_sums_pss_swappss_private_gpu_and_names(self) -> None:
        snap = mw.AppSnapshot(
            taken_at_ms=1_000,
            app_pid=100,
            appimage=None,
            processes=[
                mw.ProcSnapshot(
                    pid=100,
                    ppid=1,
                    name="cloudstream-ver",
                    role="app",
                    depth=0,
                    memory=mw.Rollup(
                        pss_bytes=20 * mw.MIB,
                        swap_pss_bytes=5 * mw.MIB,
                        private_bytes=18 * mw.MIB,
                    ),
                    gpu_bytes=4 * mw.MIB,
                ),
                mw.ProcSnapshot(
                    pid=101,
                    ppid=100,
                    name="WebKitWebProces",
                    role="child",
                    depth=1,
                    memory=mw.Rollup(
                        pss_bytes=60 * mw.MIB,
                        swap_pss_bytes=0,
                        private_bytes=50 * mw.MIB,
                    ),
                    gpu_bytes=12 * mw.MIB,
                ),
                mw.ProcSnapshot(
                    pid=102,
                    ppid=100,
                    name="WebKitWebProces",
                    role="child",
                    depth=1,
                    memory=None,
                    memory_error="exited",
                    gpu_bytes=None,
                    gpu_error="exited",
                ),
            ],
            mounts=[],
        )
        footprint, private, count, gpu, by_name = mvw.summarize_linux_snapshot(snap)
        self.assertAlmostEqual(footprint, 85.0)
        self.assertAlmostEqual(private, 68.0)
        self.assertEqual(count, 3)
        self.assertAlmostEqual(gpu, 16.0)
        self.assertEqual(
            by_name,
            {
                "WebKitWebProces": {"count": 2, "mib": 60.0},
                "cloudstream-ver": {"count": 1, "mib": 25.0},
            },
        )

    def test_summarize_linux_snapshot_none_returns_zeros(self) -> None:
        self.assertEqual(mvw.summarize_linux_snapshot(None), (0.0, 0.0, 0, 0.0, {}))

    def test_summarize_computes_peak_settled_and_released_windows(self) -> None:
        series = [
            (10.0, 320.0, 9, 280.0),
            (36.0, 140.0, 5, 110.0),
            (45.0, 120.0, 5, 100.0),
            (142.0, 40.0, 2, 30.0),
            (149.0, 36.0, 2, 28.0),
        ]
        details = [
            (10.0, 20.0, {"WebKitWebProces": {"count": 5, "mib": 250.0}}),
            (36.0, 10.0, {"WebKitWebProces": {"count": 3, "mib": 100.0}}),
            (45.0, 8.0, {"WebKitWebProces": {"count": 3, "mib": 80.0}}),
            (142.0, 2.0, {"cloudstream-ver": {"count": 1, "mib": 30.0}}),
            (149.0, 2.0, {"cloudstream-ver": {"count": 1, "mib": 28.0}}),
        ]
        report = mvw.summarize(series, "linux-test", details=details, is_windows=False)
        self.assertEqual(report["metric"], "pss_plus_swappss")
        self.assertEqual(report["peak_mib"], 320.0)
        self.assertEqual(report["peak_processes"], 9)
        self.assertEqual(report["settled_mib"], 130.0)
        self.assertEqual(report["settled_processes"], 5.0)
        self.assertEqual(report["released_mib"], 38.0)
        self.assertEqual(report["released_processes"], 2.0)
        self.assertEqual(report["peak_gpu_mib"], 20.0)
        self.assertEqual(report["peak_by_name"]["WebKitWebProces"]["count"], 5)


if __name__ == "__main__":
    unittest.main()
