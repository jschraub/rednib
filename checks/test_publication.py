import threading
import unittest
from unittest.mock import patch

from publication import recording_host


class RecordingHost(unittest.TestCase):
    def test_worker_stops_on_return_and_failure(self):
        for fail in (False, True):
            with self.subTest(fail=fail):
                worker = threading.Thread
                workers = []

                def start(**kwargs):
                    workers.append(worker(**kwargs))
                    return workers[-1]

                with patch("publication.threading.Thread", start):
                    try:
                        with recording_host("opening") as host:
                            self.assertTrue(workers[0].is_alive())
                            if fail:
                                raise InterruptedError
                    except InterruptedError:
                        self.assertTrue(fail)
                self.assertTrue(host.release.is_set())
                self.assertFalse(workers[0].is_alive())
                self.assertEqual(host.fileno(), -1)
