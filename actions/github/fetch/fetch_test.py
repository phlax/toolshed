#!/usr/bin/env python3
"""Tests for `fetch.py`, with GitHub stubbed out: `python3 -m unittest fetch_test.py`"""

import io
import json
import os
import sys
import unittest
import urllib.error
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import fetch  # noqa: E402

QUERY = "query($cursor: String) { repository { things(after: $cursor) { nodes { n } } } }"


def _page(nodes, cursor=None):
    things = dict(nodes=nodes, pageInfo=dict(hasNextPage=bool(cursor), endCursor=cursor))
    return dict(data=dict(repository=dict(things=things)))


class Response:

    def __init__(self, data):
        self.data = data

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def read(self):
        return json.dumps(self.data).encode()


def _error(code, **headers):
    return urllib.error.HTTPError("https://api", code, "error", headers, io.BytesIO(b""))


class FetchTest(unittest.TestCase):

    def setUp(self):
        self.sleep = mock.patch.object(fetch.time, "sleep").start()
        self.urlopen = mock.patch.object(fetch.urllib.request, "urlopen").start()
        mock.patch.object(fetch.sys, "stderr", io.StringIO()).start()
        self.addCleanup(mock.patch.stopall)

    def _responses(self, *responses):
        self.urlopen.side_effect = [
            response if isinstance(response, Exception) else Response(response)
            for response in responses
        ]

    def _urls(self):
        return [call.args[0].full_url for call in self.urlopen.call_args_list]

    def _bodies(self):
        return [json.loads(call.args[0].data) for call in self.urlopen.call_args_list]

    def test_rest(self):
        self._responses(dict(name="toolshed"))
        request = dict(id="repo", path="/repos/o/r", params=dict(a="b c"))
        self.assertEqual(fetch.fetch(request, "TOKEN"), dict(name="toolshed"))
        self.assertEqual(self._urls(), ["https://api.github.com/repos/o/r?a=b+c"])
        sent = self.urlopen.call_args.args[0]
        self.assertEqual(sent.get_header("Authorization"), "Bearer TOKEN")

    def test_rest_without_a_token(self):
        self._responses([])
        fetch.fetch(dict(id="refs", path="/repos/o/r/git/matching-refs/heads/v"), None)
        self.assertIsNone(self.urlopen.call_args.args[0].get_header("Authorization"))

    def test_rest_paged_by_key(self):
        full = [dict(n=n) for n in range(fetch.PER_PAGE)]
        self._responses(dict(jobs=full), dict(jobs=[dict(n="last")]))
        request = dict(id=1, path="/runs/1/jobs", params=dict(filter="latest"), paged="jobs")
        self.assertEqual(fetch.fetch(request, None), full + [dict(n="last")])
        self.assertEqual(
            self._urls(), [
                "https://api.github.com/runs/1/jobs?filter=latest&per_page=100&page=1",
                "https://api.github.com/runs/1/jobs?filter=latest&per_page=100&page=2",
            ])

    def test_rest_paged_lists(self):
        full = list(range(fetch.PER_PAGE))
        self._responses(full, [])
        self.assertEqual(fetch.fetch(dict(id=1, path="/things", paged=True), None), full)
        self.assertEqual(self.urlopen.call_count, 2)

    def test_rest_error_is_raised(self):
        self._responses(_error(404))
        with self.assertRaises(urllib.error.HTTPError):
            fetch.fetch(dict(id=1, path="/nothing"), None)
        self.sleep.assert_not_called()

    def test_rest_server_error_is_retried(self):
        self._responses(_error(502), TimeoutError(), dict(ok=True))
        self.assertEqual(fetch.fetch(dict(id=1, path="/flaky"), None), dict(ok=True))
        self.assertEqual([call.args[0] for call in self.sleep.call_args_list], [5, 10])

    def test_rest_rate_limit_is_waited_for(self):
        limited = _error(403, **{"x-ratelimit-remaining": "0", "x-ratelimit-reset": "1060"})
        self._responses(limited, dict(ok=True))
        with mock.patch.object(fetch.time, "time", return_value=1000):
            self.assertEqual(fetch.fetch(dict(id=1, path="/limited"), None), dict(ok=True))
        self.sleep.assert_called_once_with(65)

    def test_rest_gives_up(self):
        self._responses(*[_error(500)] * 6)
        with self.assertRaises(RuntimeError):
            fetch.fetch(dict(id=1, path="/broken"), None)

    def test_graphql(self):
        self._responses(dict(data=dict(viewer=dict(login="me"))))
        request = dict(id="me", query="{ viewer { login } }", variables=dict(a=1))
        self.assertEqual(fetch.fetch(request, None), dict(viewer=dict(login="me")))
        self.assertEqual(self._urls(), ["https://api.github.com/graphql"])
        self.assertEqual(self._bodies(), [dict(query="{ viewer { login } }", variables=dict(a=1))])

    def test_graphql_connection_is_paged(self):
        self._responses(_page([1, 2], "CURSOR"), _page([3]))
        request = dict(
            id="things",
            query=QUERY,
            variables=dict(owner="o"),
            connection=["repository", "things"])
        self.assertEqual(fetch.fetch(request, None), [1, 2, 3])
        self.assertEqual(
            [body["variables"] for body in self._bodies()],
            [dict(owner="o", cursor=None), dict(owner="o", cursor="CURSOR")])

    def test_graphql_connection_which_is_not_there(self):
        self._responses(dict(data=dict(repository=None)))
        request = dict(id="things", query=QUERY, connection=["repository", "things"])
        self.assertEqual(fetch.fetch(request, None), [])

    def test_graphql_error_is_retried(self):
        self._responses(dict(errors=[dict(message="timeout")]), dict(data=dict(ok=True)))
        self.assertEqual(fetch.fetch(dict(id=1, query="{ ok }"), None), dict(ok=True))
        self.sleep.assert_called_once_with(10)

    def test_graphql_rate_limit_is_waited_for(self):
        self._responses(
            dict(errors=[dict(type="RATE_LIMITED", message="limited")]),
            dict(resources=dict(graphql=dict(reset=1030))), dict(data=dict(ok=True)))
        with mock.patch.object(fetch.time, "time", return_value=1000):
            self.assertEqual(fetch.fetch(dict(id=1, query="{ ok }"), None), dict(ok=True))
        self.assertEqual(self._urls()[1], "https://api.github.com/rate_limit")
        self.sleep.assert_called_once_with(35)

    def test_graphql_gives_up(self):
        self._responses(*[dict(errors=[dict(message="broken")])] * 4)
        with self.assertRaises(RuntimeError):
            fetch.fetch(dict(id=1, query="{ ok }"), None)

    def test_fetch_all_is_by_id_in_the_order_asked_for(self):
        requests = [
            dict(id="b", path="/b"),
            dict(id=7, query="{ seven }"),
            dict(id="a", path="/a"),
        ]
        with mock.patch.object(fetch, "fetch", side_effect=lambda request, token: request["id"]):
            fetched = fetch.fetch_all(requests, None)
        self.assertEqual(list(fetched.items()), [("b", "b"), ("7", 7), ("a", "a")])

    def test_fetch_all_needs_ids_which_differ(self):
        with self.assertRaises(SystemExit):
            fetch.fetch_all([dict(id=1, path="/a"), dict(id="1", path="/b")], None)

    def test_fetch_all_needs_a_path_or_a_query(self):
        with self.assertRaises(SystemExit):
            fetch.fetch_all([dict(id=1)], None)
        with self.assertRaises(SystemExit):
            fetch.fetch_all([dict(id=1, path="/a", query="{ a }")], None)


if __name__ == "__main__":
    unittest.main()
