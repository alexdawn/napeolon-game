"""Open game logs whether plain (.jsonl) or gzipped (.jsonl.gz), as text."""

import gzip


def open_log(path):
    with open(path, "rb") as f:
        gz = f.read(2) == b"\x1f\x8b"
    return gzip.open(path, "rt") if gz else open(path)
