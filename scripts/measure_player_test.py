#!/usr/bin/env python3
"""Unit tests for scripts/measure_player.py (its pure parts; playing needs Windows and a clip)."""

import unittest

import measure_player as mp


class RangeTests(unittest.TestCase):
    def test_a_range_is_cut_to_the_file(self) -> None:
        self.assertEqual(mp.parse_range("bytes=0-", 100), (0, 99))
        self.assertEqual(mp.parse_range("bytes=10-500", 100), (10, 99))
        self.assertEqual(mp.parse_range("bytes=10-19", 100), (10, 19))

    def test_no_usable_range_means_the_whole_file(self) -> None:
        for header in (None, "", "bytes=100-", "bytes=-5", "items=0-1"):
            self.assertIsNone(mp.parse_range(header, 100), header)


class SmallPcTests(unittest.TestCase):
    def test_a_share_of_one_thread_is_told_as_a_share_of_all(self) -> None:
        self.assertEqual(mp.share_of_all_threads(50, 16), 312)
        self.assertEqual(mp.share_of_all_threads(100, 1), 10000)
        self.assertEqual(mp.share_of_all_threads(1, 1000), 1)


class CounterTests(unittest.TestCase):
    def test_engines_and_memory_are_added_up_per_kind(self) -> None:
        counters = "\n".join(
            [
                r"\\pc\gpu engine(pid_1_luid_0_phys_0_eng_0_engtype_3d)\utilization percentage|1.25",
                r"\\pc\gpu engine(pid_1_luid_0_phys_0_eng_1_engtype_3d)\utilization percentage|1.25",
                rf"\\pc\process(app)\private bytes|{3 * 2**20}",
                "",
            ]
        )
        self.assertEqual(mp.add_up(counters), {"3d": 2.5, "private bytes": 3.0})

    def test_idle_engines_are_left_out(self) -> None:
        line = r"\\pc\gpu engine(pid_1_eng_0_engtype_copy)\utilization percentage|0.01"
        self.assertEqual(mp.add_up(line), {})


    def test_another_running_app_is_noticed(self) -> None:
        tasks = '"Explorer.exe","12","Console","1","9 K"\n"cloudstream.exe","34","Console","1","9 K"\n'
        self.assertEqual(mp.running_apps(tasks), ["34"])
        self.assertEqual(mp.running_apps("INFO: no tasks\n"), [])


class RuntimeTests(unittest.TestCase):
    def test_the_made_up_plugin_offers_one_film_and_each_stream_once(self) -> None:
        sources = [("http://v.test/clip", 1440), ("http://v.test/small", 1080)]
        home = mp.runtime_reply("main_page", {}, sources)
        self.assertEqual(home["items"][0]["list"][0]["name"], "Sample Film")
        first = mp.runtime_reply("poll_link_search", {}, sources)
        offered = [(link["url"], link["quality"]) for link in first["links"]]
        self.assertEqual(offered, sources)
        later = mp.runtime_reply("poll_link_search", {"fromLink": first["nextLink"]}, sources)
        self.assertEqual(later["links"], [], "a stream is offered once")

    def test_an_unknown_question_gets_an_empty_answer(self) -> None:
        self.assertIsNone(mp.runtime_reply("something_new", {}, []))


if __name__ == "__main__":
    unittest.main()
