#!/usr/bin/env python3
"""Fetch what is asked for from the GitHub API.

Reads a JSON list of requests and writes a JSON object of what GitHub returned for each, by `id`.

A REST request is `{id, path, params, paged}`. Without `paged` what is written is the response.
With it every page is fetched and their items written: `paged` is the key of the list in a page,
or `true` where a page is the list.

A GraphQL request is `{id, query, variables, connection}`. Without `connection` what is written
is the response's data. With it the query is one which takes a `$cursor` and asks for the
`pageInfo { hasNextPage endCursor }` of a connection, `connection` is the path to that in the
data, and what is written is the connection's nodes from every page. A path which leads nowhere,
eg to a ref which does not exist, has no nodes.

Nothing is worked out here: what to ask for, and what to make of it, is for whatever calls this.
What is here is what talking to GitHub takes: paging, rate limits, timeouts and retries.
"""

import argparse
import concurrent.futures
import http.client
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

GITHUB_API = os.environ.get("GITHUB_API_URL") or "https://api.github.com"
PER_PAGE = 100
# REST requests are made together, GraphQL ones in turn as they are the heavier.
WORKERS = 4


def _request(url, token, data=None):
    for attempt in range(6):
        req = urllib.request.Request(url, data=data)
        req.add_header("Accept", "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version", "2022-11-28")
        if token:
            req.add_header("Authorization", f"Bearer {token}")
        try:
            with urllib.request.urlopen(req, timeout=120) as r:
                return json.loads(r.read())
        except urllib.error.HTTPError as e:
            limited = e.code == 429 or (
                e.code == 403 and e.headers.get("x-ratelimit-remaining") == "0")
            if limited:
                reset = int(e.headers.get("x-ratelimit-reset") or 0)
                wait = max(reset - time.time(), 0) + 5
                print(f"Rate limited, waiting {wait:.0f}s", file=sys.stderr)
                time.sleep(wait)
            elif e.code >= 500:
                time.sleep(5 * (attempt + 1))
            else:
                raise
        except (OSError, http.client.HTTPException):
            # Timeouts and dropped connections
            time.sleep(5 * (attempt + 1))
    raise RuntimeError(f"Giving up on {url}")


def _get(path, token, **params):
    url = f"{GITHUB_API}{path}"
    if params:
        url = f"{url}?{urllib.parse.urlencode(params)}"
    return _request(url, token)


def _paged(path, token, key, **params):
    items, page = [], 1
    while True:
        data = _get(path, token, **params, per_page=PER_PAGE, page=page)
        chunk = data if key is True else data[key]
        items += chunk
        if len(chunk) < PER_PAGE:
            return items
        page += 1


def _graphql(query, token, **variables):
    body = json.dumps(dict(query=query, variables=variables)).encode()
    attempt = 0
    while attempt < 4:
        data = _request(f"{GITHUB_API}/graphql", token, body)
        if not data.get("errors"):
            return data["data"]
        print(f"GraphQL: {data['errors'][0].get('message')}", file=sys.stderr)
        if any(error.get("type") == "RATE_LIMITED" for error in data["errors"]):
            # Unlike the REST API this is not an HTTP error, and does not say when it ends.
            reset = _get("/rate_limit", token)["resources"]["graphql"]["reset"]
            wait = max(reset - time.time(), 0) + 5
            print(f"Rate limited, waiting {wait:.0f}s", file=sys.stderr)
            time.sleep(wait)
            continue
        # Mostly timeouts, which pass.
        attempt += 1
        time.sleep(10 * attempt)
    raise RuntimeError(f"GraphQL query failed: {data['errors']}")


def _connection(query, token, path, variables):
    nodes, cursor = [], None
    while True:
        found = _graphql(query, token, **variables, cursor=cursor)
        for key in path:
            found = found.get(key)
            if found is None:
                return nodes
        nodes += found["nodes"]
        if not found["pageInfo"]["hasNextPage"]:
            return nodes
        cursor = found["pageInfo"]["endCursor"]


def fetch(request, token):
    """What GitHub returns for a request."""
    if "query" in request:
        variables = request.get("variables") or {}
        if request.get("connection"):
            return _connection(request["query"], token, request["connection"], variables)
        return _graphql(request["query"], token, **variables)
    params = request.get("params") or {}
    if request.get("paged"):
        return _paged(request["path"], token, request["paged"], **params)
    return _get(request["path"], token, **params)


def fetch_all(requests, token):
    """What GitHub returns for each request, by its id and in the order asked for."""
    ids = [str(request["id"]) for request in requests]
    if len(set(ids)) != len(ids):
        raise SystemExit("Requests need ids which differ")
    for request in requests:
        if ("query" in request) == ("path" in request):
            raise SystemExit(f"Request {request['id']} needs a path or a query")
    fetched = {}
    with concurrent.futures.ThreadPoolExecutor(WORKERS) as executor:
        rest = {
            str(request["id"]): executor.submit(fetch, request, token)
            for request in requests if "path" in request
        }
        for request in requests:
            if "query" in request:
                fetched[str(request["id"])] = fetch(request, token)
        for request_id, future in rest.items():
            fetched[request_id] = future.result()
    return {request_id: fetched[request_id] for request_id in ids}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--requests", required=True, help="File with a JSON list of requests.")
    parser.add_argument("--out", required=True, help="Where to write what is fetched (JSON).")
    args = parser.parse_args()
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")

    with open(args.requests) as f:
        requests = json.load(f)
    fetched = fetch_all(requests, token)
    for request_id, found in fetched.items():
        size = f"{len(found)} items" if isinstance(found, list) else "fetched"
        print(f"{request_id}: {size}", file=sys.stderr)
    with open(args.out, "w") as f:
        json.dump(fetched, f)
        f.write("\n")


if __name__ == "__main__":
    main()
