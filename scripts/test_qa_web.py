"""Regression: QA must never contact an existing server on its fixed port."""
import errno
import socket
import sys
import unittest
from unittest.mock import patch

import qa_web


class ExistingServerTest(unittest.TestCase):
    def test_busy_port_rejected_before_launch_or_request(self):
        # Run in a private network namespace: this listener is our fixture,
        # never the operator's server. No HTTP handler or real media is needed.
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 8780))
            listener.listen()
            with patch.object(sys, 'argv', ['qa_web.py', '--binary', '/bin/false']), \
                 patch.object(qa_web, 'request', side_effect=AssertionError('Contacted existing server')) as request, \
                 patch.object(qa_web.subprocess, 'Popen') as launch:
                launch.return_value.poll.return_value = None
                with self.assertRaises(OSError) as caught:
                    qa_web.main()
                self.assertEqual(caught.exception.errno, errno.EADDRINUSE)
                request.assert_not_called()
                launch.assert_not_called()


if __name__ == '__main__':
    unittest.main()
