#!/usr/bin/env python3
"""Unit tests for scripts/memwatch.py (pure parsers, ancestry classification, formatting)."""

import unittest

import memwatch as mw


class MemwatchParserTests(unittest.TestCase):
    def test_parse_proc_stat_handles_spaces_and_parens_in_name(self) -> None:
        line = "2787 (cloud stream (1)) S 1400 2787 1400 0 -1 4194304 10 0 0 0"
        self.assertEqual(mw.parse_proc_stat(line), (2787, "cloud stream (1)", 1400))
        self.assertIsNone(mw.parse_proc_stat("broken"))

    def test_parse_smaps_rollup_uses_pss_plus_swap_pss(self) -> None:
        text = "\n".join(
            [
                "55f1-7fff ---p 00000000 00:00 0 [rollup]",
                "Rss:              20000 kB",
                "Pss:              10000 kB",
                "Pss_Anon:          8000 kB",
                "Pss_File:          2000 kB",
                "Pss_Shmem:            0 kB",
                "Private_Clean:     1000 kB",
                "Private_Dirty:     7000 kB",
                "Swap:              4000 kB",
                "SwapPss:           3000 kB",
            ]
        )
        rollup = mw.parse_smaps_rollup(text)
        self.assertEqual(rollup.pss_bytes, 10000 * 1024)
        self.assertEqual(rollup.swap_pss_bytes, 3000 * 1024)
        self.assertEqual(rollup.footprint_bytes, 13000 * 1024)
        self.assertTrue(rollup.swap_exact)

    def test_parse_drm_fdinfo_handles_mib_and_deduplicates_clients(self) -> None:
        fd1 = "\n".join(
            [
                "drm-driver:\tamdgpu",
                "drm-pdev:\t0000:03:00.0",
                "drm-client-id:\t71",
                "drm-resident-vram:\t280 MiB",
                "drm-resident-gtt:\t25600 KiB",
            ]
        )
        fd2 = fd1  # Same client open on a second fd.
        c1 = mw.parse_drm_fdinfo(fd1)
        c2 = mw.parse_drm_fdinfo(fd2)
        assert c1 is not None and c2 is not None
        deduped = mw.dedupe_gpu_clients([c1, c2])
        self.assertEqual(len(deduped), 1)
        self.assertEqual(deduped[0].regions["vram"], 280 * mw.MIB)
        self.assertEqual(deduped[0].regions["gtt"], 25600 * mw.KIB)
        self.assertIsNone(mw.parse_drm_fdinfo("pos:\t0\nflags:\t0100002\n"))

    def test_classify_tree_uses_ancestry_and_excludes_foreign_webkit(self) -> None:
        appimage = "/home/user/CloudStream-0.6.0-x86_64.AppImage"
        procs = [
            mw.ProcBasic(1, 0, "systemd", ["/sbin/init"]),
            mw.ProcBasic(100, 1, "cloudstream", ["/tmp/.mount_CloudS1/usr/bin/cloudstream"]),
            mw.ProcBasic(101, 100, "cloudstream-jvm", ["/tmp/.mount_CloudS1/usr/jre/bin/cloudstream-jvm"]),
            mw.ProcBasic(102, 100, "cloudstream-ver", ["/tmp/.mount_CloudS1/usr/bin/cloudstream-verify"]),
            mw.ProcBasic(103, 102, "WebKitNetworkPr", ["/usr/lib/webkit2gtk-4.1/WebKitNetworkProcess"]),
            # Foreign app's WebKit process must NEVER be included:
            mw.ProcBasic(200, 1, "handy", ["/usr/bin/handy"]),
            mw.ProcBasic(201, 200, "WebKitNetworkPr", ["/usr/lib/webkit2gtk-4.1/WebKitNetworkProcess"]),
            # AppImage FUSE runtime sibling:
            mw.ProcBasic(300, 1, "CloudStream-0.6", [appimage]),
        ]
        tree = mw.classify_tree(procs, 100, appimage)
        roles = [(p.pid, role, depth) for p, role, depth in tree]
        self.assertEqual(
            roles,
            [
                (100, "app", 0),
                (101, "plugin jvm", 1),
                (102, "webview helper", 1),
                (103, "webview", 2),
                (300, "appimage runtime", 0),
            ],
        )

    def test_parse_smaps_regions_groups_and_tags_library_origin(self) -> None:
        smaps = "\n".join(
            [
                "7f00-7f10 r-xp 00000000 08:01 1 /usr/lib/libmpv.so.2.6.0",
                "Pss: 2048 kB",
                "SwapPss: 0 kB",
                "7f20-7f30 rw-p 00000000 00:00 0 ",
                "Pss: 4096 kB",
                "SwapPss: 1024 kB",
                "7f40-7f50 r-xp 00000000 08:01 2 /tmp/.mount_CloudS1/usr/lib/libfoo.so.1",
                "Pss: 512 kB",
                "SwapPss: 0 kB",
            ]
        )
        regions = mw.parse_smaps_regions(smaps, exe="/tmp/.mount_CloudS1/usr/bin/cloudstream")
        self.assertEqual([(r.label, r.kind, r.footprint_bytes) for r in regions], [
            ("[anonymous]", "anonymous", 5120 * 1024),
            ("libmpv.so.2.6.0", "lib system", 2048 * 1024),
            ("libfoo.so.1", "lib appimage", 512 * 1024),
        ])

    def test_parse_appimage_mounts_finds_cloudstream_mounts_only(self) -> None:
        mountinfo = "\n".join(
            [
                "10 1 0:42 / /tmp/.mount_CloudSabc123 ro - fuse.AppImage",
                "11 1 0:43 / /tmp/.mount_OtherApp ro - fuse.AppImage",
            ]
        )
        self.assertEqual(mw.parse_appimage_mounts(mountinfo), ["/tmp/.mount_CloudSabc123"])

    def test_snapshot_formatting_and_json_structure(self) -> None:
        snap = mw.AppSnapshot(
            taken_at_ms=1_000,
            app_pid=100,
            appimage="/home/user/CloudStream-0.6.0-x86_64.AppImage",
            processes=[
                mw.ProcSnapshot(
                    pid=100,
                    ppid=1,
                    name="cloudstream",
                    role="app",
                    depth=0,
                    memory=mw.Rollup(pss_bytes=100 * mw.MIB, swap_pss_bytes=20 * mw.MIB),
                    gpu_bytes=50 * mw.MIB,
                    gpu_regions={"vram": 50 * mw.MIB},
                ),
                mw.ProcSnapshot(
                    pid=103,
                    ppid=102,
                    name="WebKitWebProces",
                    role="webview",
                    depth=2,
                    memory=None,
                    memory_error="access denied",
                ),
            ],
            mounts=[mw.MountStatus("/tmp/.mount_CloudSstale", in_use=False)],
        )
        payload = mw.snapshot_to_dict(snap)
        self.assertEqual(payload["totals"]["footprint_mib"], 120.0)
        self.assertEqual(payload["totals"]["gpu_mib"], 50.0)
        self.assertEqual(payload["totals"]["unread_count"], 1)
        table = mw.format_table(snap)
        self.assertIn("120.0 MiB", table)
        self.assertIn("access denied", table)
        self.assertIn("STALE", table)


if __name__ == "__main__":
    unittest.main()
