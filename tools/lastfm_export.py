"""Export a Last.fm user's history to CSV (stdlib only).

Usage:
  set LASTFM_API_KEY=yourkey     (free: https://www.last.fm/api/account/create)
  python lastfm_export.py Tom_Neverwinter [outdir]
  python lastfm_export.py --selftest

Writes: scrobbles.csv, loved.csv, top_tracks.csv, seasonal_candidates.csv
"""
import csv, json, os, sys, time, urllib.error, urllib.parse, urllib.request
from collections import defaultdict
from datetime import datetime, timezone

API = "https://ws.audioscrobbler.com/2.0/"


def as_list(x):
    # Last.fm returns a bare object instead of a list when there's exactly one item.
    return x if isinstance(x, list) else ([x] if x else [])


class LastfmError(Exception):
    pass


def call(method, key, **params):
    q = urllib.parse.urlencode({"method": method, "api_key": key, "format": "json", **params})
    for attempt in range(6):
        try:
            try:
                with urllib.request.urlopen(API + "?" + q, timeout=30) as r:
                    data = json.load(r)
            except urllib.error.HTTPError as e:
                data = json.load(e)  # Last.fm puts the real error code in the body of 4xx/5xx replies
            if "error" not in data:
                return data
            if data["error"] not in (8, 11, 16, 29):  # retryable: backend, offline, temp, rate limit
                raise LastfmError(data["error"], data.get("message"))
        except (OSError, ValueError) as e:
            print(f"  network error ({e}), retrying", file=sys.stderr)
        time.sleep(2 ** attempt)
    sys.exit(f"gave up on {method} {params}")


def pages(method, key, root, **params):
    page, total = 1, 1
    while page <= total:
        data = call(method, key, page=page, limit=200, **params)[root]
        total = int(data["@attr"]["totalPages"] or 0)
        print(f"  {method} page {page}/{total}", file=sys.stderr)
        yield from as_list(data.get("track"))
        page += 1
        time.sleep(0.25)  # stay well under the API rate limit


def parse_scrobble(t):
    if t.get("@attr", {}).get("nowplaying"):
        return None  # currently playing, has no timestamp yet
    uts = int(t["date"]["uts"])
    return {
        "utc": datetime.fromtimestamp(uts, timezone.utc).isoformat(),
        "artist": t["artist"]["#text"],
        "track": t["name"],
        "album": t["album"]["#text"],
        "track_mbid": t.get("mbid", ""),
    }


def seasonal_candidates(scrobbles, min_plays=3, share=0.8):
    """Tracks whose plays mostly fall in Nov/Dec: likely holiday music."""
    months = defaultdict(list)
    for s in scrobbles:
        months[(s["artist"], s["track"])].append(int(s["utc"][5:7]))
    out = []
    for (artist, track), ms in months.items():
        holiday = sum(m in (11, 12) for m in ms)
        if len(ms) >= min_plays and holiday / len(ms) >= share:
            out.append({"artist": artist, "track": track, "plays": len(ms), "nov_dec_share": round(holiday / len(ms), 2)})
    return sorted(out, key=lambda r: -r["plays"])


def write(path, rows, fields):
    with open(path, "w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=fields)
        w.writeheader()
        w.writerows(rows)
    print(f"wrote {len(rows)} rows -> {path}")


def selftest():
    t = {"artist": {"#text": "A"}, "name": "Jingle", "album": {"#text": "X"}, "date": {"uts": "1703462400"}, "mbid": ""}
    s = parse_scrobble(t)
    assert s["utc"].startswith("2023-12-25") and s["artist"] == "A"
    assert parse_scrobble({**t, "@attr": {"nowplaying": "true"}}) is None
    assert as_list({"a": 1}) == [{"a": 1}] and as_list(None) == []
    july = {**s, "utc": "2023-07-04T00:00:00+00:00", "track": "Summer"}
    c = seasonal_candidates([s, s, s, july, july, july])
    assert [r["track"] for r in c] == ["Jingle"], c
    print("selftest ok")


def env_file_key():
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".env")
    if os.path.exists(path):
        for line in open(path, encoding="utf-8"):
            name, _, value = line.strip().partition("=")
            if name == "LASTFM_API_KEY":
                return value


def main():
    if sys.argv[1:] == ["--selftest"]:
        return selftest()
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    key = os.environ.get("LASTFM_API_KEY") or env_file_key() or sys.exit("set LASTFM_API_KEY or put it in ../.env")
    user = sys.argv[1]
    out = sys.argv[2] if len(sys.argv) > 2 else "lastfm_export"
    os.makedirs(out, exist_ok=True)

    try:
        scrobbles = [s for s in map(parse_scrobble, pages("user.getrecenttracks", key, "recenttracks", user=user)) if s]
        write(os.path.join(out, "scrobbles.csv"), scrobbles, ["utc", "artist", "track", "album", "track_mbid"])
    except LastfmError as e:
        scrobbles = None
        print(f"SKIPPED scrobbles: Last.fm error {e.args[0]}: {e.args[1]}"
              + (" -> turn off 'Hide recent listening' at https://www.last.fm/settings/privacy" if e.args[0] == 17 else ""))

    loved = [{"artist": t["artist"]["name"], "track": t["name"],
              "loved_utc": datetime.fromtimestamp(int(t["date"]["uts"]), timezone.utc).isoformat()}
             for t in pages("user.getlovedtracks", key, "lovedtracks", user=user)]
    write(os.path.join(out, "loved.csv"), loved, ["artist", "track", "loved_utc"])

    top = [{"artist": t["artist"]["name"], "track": t["name"], "playcount": t["playcount"]}
           for t in pages("user.gettoptracks", key, "toptracks", user=user, period="overall")]
    write(os.path.join(out, "top_tracks.csv"), top, ["artist", "track", "playcount"])

    if scrobbles is not None:
        write(os.path.join(out, "seasonal_candidates.csv"), seasonal_candidates(scrobbles),
              ["artist", "track", "plays", "nov_dec_share"])


if __name__ == "__main__":
    main()
