import json
import unittest
from subprocess import CompletedProcess
from unittest.mock import patch

from opencode_routing import EXPECTED, MODEL, PROMPT, live_review


def result(data):
    return CompletedProcess([], 0, json.dumps(data).encode())


OAUTH = {"type": "credential", "method": "oauth"}
ACCOUNT = result([{"id": "openai", "connections": [OAUTH]}])
ACTIVE = dict(MODEL, enabled=True, status="active",
              settings={"baseURL": "https://chatgpt.com/backend-api/codex"})
CATALOG = result({"data": [ACTIVE]})


class Routing(unittest.TestCase):
    @patch("opencode_routing.subprocess.run")
    def test_rejects_missing_ambiguous_or_expired_login_before_generation(self, run):
        for connections in [[], [OAUTH, OAUTH], [dict(OAUTH, method="key")],
                            [dict(OAUTH, status={"status": "needs_auth"})]]:
            run.reset_mock()
            run.return_value = result([{"id": "openai", "connections": connections}])
            with self.assertRaisesRegex(RuntimeError, "OAuth"):
                live_review()
            self.assertEqual(run.call_count, 1)

    @patch("opencode_routing.subprocess.run")
    def test_rejects_wrong_endpoint_and_model(self, run):
        for models in [[], [ACTIVE, ACTIVE], [dict(ACTIVE, enabled=False)],
                       [dict(ACTIVE, id="other")], [dict(ACTIVE, settings={"baseURL": "other"})]]:
            run.reset_mock()
            run.side_effect = [ACCOUNT, result({"data": models})]
            with self.assertRaisesRegex(RuntimeError, "ChatGPT"):
                live_review()
            self.assertEqual(run.call_count, 2)

    @patch.dict("os.environ", {"OPENAI_API_KEY": "fixture"})
    @patch("opencode_routing.subprocess.run")
    def test_one_fixed_request_and_no_retry(self, run):
        for answer in [EXPECTED, {"risk": "none", "line": 1}, {"risk": "panic", "line": True}, None]:
            run.reset_mock()
            run.side_effect = [ACCOUNT, CATALOG, result({"data": {"text": json.dumps(answer)}})
                               if answer else CompletedProcess([], 1)]
            if answer is EXPECTED:
                self.assertEqual(live_review(), EXPECTED)
            else:
                with self.assertRaises(RuntimeError):
                    live_review()
            self.assertEqual(run.call_count, 3)
            request = run.call_args.args[0]
            self.assertEqual(request[1:-1], ["api", "post", "/api/experimental/generate/text", "--data"])
            self.assertEqual(json.loads(request[-1]), {"model": MODEL, "prompt": PROMPT})
            self.assertNotIn("OPENAI_API_KEY", run.call_args.kwargs["env"])
