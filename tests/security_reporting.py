"""Offline activation checks. No credentials, network requests or settings changes."""
import sys
import unittest
from pathlib import Path
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scripts.security_reporting import REPO, ROOT, REPORTING, check

PUBLIC = dict(full_name=REPO, visibility="public", private=False, permissions={"admin":True})


class ReportingTests(unittest.TestCase):
    def test_private_or_unconfirmed(self):
        for update in (False, True):
            for metadata in (dict(PUBLIC, private=True, visibility="private"),
                             dict(PUBLIC, private=True), dict(full_name=REPO)):
                api = Mock(return_value=metadata)
                self.assertEqual(check(update, api), 2)
                api.assert_called_once_with(ROOT)

    def test_wrong_repository(self):
        api = Mock(return_value=dict(PUBLIC, full_name="other/repo"))
        with self.assertRaises(ValueError):
            check(True, api)
        api.assert_called_once_with(ROOT)

    def test_read_only_and_already_enabled(self):
        for enabled, update in ((False, False), (True, False), (True, True)):
            api = Mock(side_effect=[PUBLIC, dict(enabled=enabled)])
            self.assertEqual(check(update, api), 0 if enabled else 1)
            self.assertEqual(api.call_args_list, [call(ROOT), call(REPORTING)])

    def test_bad_status_or_missing_admin(self):
        for repo, status in ((PUBLIC, {}), (dict(PUBLIC, permissions={}), dict(enabled=False))):
            api = Mock(side_effect=[repo,status])
            with self.assertRaises(ValueError):
                check(True, api)
            self.assertEqual(api.call_args_list, [call(ROOT), call(REPORTING)])

    def test_activation_must_read_back(self):
        for confirmed in (False, True):
            api = Mock(side_effect=[PUBLIC, dict(enabled=False), None, dict(enabled=confirmed)])
            if confirmed:
                self.assertEqual(check(True, api), 0)
            else:
                with self.assertRaises(ValueError):
                    check(True, api)
            self.assertEqual(api.call_args_list, [call(ROOT), call(REPORTING),
                                                 call(REPORTING, "PUT"), call(REPORTING)])


if __name__ == "__main__":
    with patch("builtins.print"):
        unittest.main()
