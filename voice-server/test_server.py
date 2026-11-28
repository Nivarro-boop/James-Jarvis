import contextlib
import http.client
import io
import json
import sys
import threading
import unittest
from unittest.mock import Mock, patch

import server


class VoiceStartupTests(unittest.TestCase):
    def load_with(self, warmup):
        model = Mock()
        model.generate_custom_voice.side_effect = warmup
        qwen = Mock()
        qwen.Qwen3TTSModel.from_pretrained.return_value = model
        torch = Mock()
        torch.cuda.is_available.return_value = False
        with patch.dict(sys.modules, {"qwen_tts": qwen, "torch": torch}):
            server.load_model("test-model")
        return model

    def setUp(self):
        original = server.state.copy()
        self.addCleanup(server.state.update, original)
        server.state.update(model=None, ready=False, error="")

    def test_warmup_completes_before_ready(self):
        def warmup(**_):
            self.assertFalse(server.state["ready"])

        with contextlib.redirect_stdout(io.StringIO()):
            model = self.load_with(warmup)
        model.generate_custom_voice.assert_called_once()
        self.assertIs(server.state["model"], model)
        self.assertTrue(server.state["ready"])

    def test_warmup_failure_reports_error_and_releases_model(self):
        with contextlib.redirect_stderr(io.StringIO()):
            self.load_with(RuntimeError("warmup failed"))
        self.assertFalse(server.state["ready"])
        self.assertIsNone(server.state["model"])
        self.assertIn("warmup failed", server.state["error"])


class VoiceRequestTests(unittest.TestCase):
    def test_valid_request_after_missing_text(self):
        model = Mock()
        model.generate_custom_voice.return_value = (["samples"], 24000)
        with patch.dict(server.state, model=model, ready=True), patch.object(server.Handler, "token", "test-token"), \
                patch.object(server, "wav_bytes", return_value=b"test audio"):
            with server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler) as httpd:
                worker = threading.Thread(target=httpd.serve_forever)
                worker.start()
                client = http.client.HTTPConnection("127.0.0.1", httpd.server_port, timeout=3)
                try:
                    headers = {"Authorization": "Bearer test-token", "Content-Type": "application/json"}
                    client.request("POST", "/speak", json.dumps({}), headers)
                    response = client.getresponse()
                    self.assertEqual(response.status, 400)
                    response.read()
                    model.generate_custom_voice.assert_not_called()
                    client.request("POST", "/speak", json.dumps({"text": " Hallo "}), headers)
                    response = client.getresponse()
                    self.assertEqual(response.status, 200)
                    self.assertEqual(response.getheader("Content-Type"), "audio/wav")
                    self.assertEqual(response.read(), b"test audio")
                    model.generate_custom_voice.assert_called_once_with(text="Hallo", language="German", speaker="Ryan")
                finally:
                    client.close()
                    httpd.shutdown()
                    worker.join()
