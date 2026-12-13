import json
import os
import re
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from io import BytesIO
from statistics import median
from subprocess import CalledProcessError, TimeoutExpired, check_output
from zipfile import BadZipFile, ZipFile

# These messages bracket verification, excluding test case preparation.
event = re.compile(
    r"^(\S+) test ([\w:]+) \.\.\. (?:verify start$|emit results to .*/crates/(\w+)/src/)",
    re.MULTILINE,
)


def run_timings(archive):
    durations = {}
    for path in archive.namelist():
        if not re.fullmatch(r"\d+_Verify \(\d+\)\.txt", path):
            continue
        starts = {}
        log = archive.read(path).decode("utf-8-sig", errors="replace")
        for stamp, name, package in event.findall(log):
            # The runner logs UTC timestamps with seven fractional digits.
            time = datetime.fromisoformat(stamp[:26])
            if not package:
                starts[name] = time
            elif name in starts:
                elapsed = time - starts.pop(name)
                durations[f"{package}::{name}"] = round(elapsed.total_seconds() * 1000)
    return durations


def download(url):
    try:
        return check_output(["gh", "api", url], timeout=20)
    except (CalledProcessError, TimeoutExpired) as error:
        print(f"::warning::Could not fetch verification history: {error}")
        return None


def read_run(url):
    data = download(url)
    if data is None:
        return {}
    try:
        with ZipFile(BytesIO(data)) as archive:
            return run_timings(archive)
    except (BadZipFile, ValueError) as error:
        print(f"::warning::Skipping invalid verification log {url}: {error}")
        return {}


def main():
    base = f"repos/{os.environ['GITHUB_REPOSITORY']}/actions"
    runs = download(
        f"{base}/workflows/ci.yml/runs?branch=master&status=success&per_page=3"
    )
    samples = defaultdict(list)
    if runs:
        urls = [
            f"{base}/runs/{run['id']}/logs" for run in json.loads(runs)["workflow_runs"]
        ]
        with ThreadPoolExecutor() as pool:
            for durations in pool.map(read_run, urls):
                for test, ms in durations.items():
                    samples[test].append(ms)

    timings = {test: median(values) for test, values in samples.items()}
    if not timings:
        print("::warning::No verification history, distributing tests evenly")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"timings={json.dumps(timings)}", file=output)


if __name__ == "__main__":
    main()
