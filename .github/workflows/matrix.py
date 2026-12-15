import json
import os
import re
import sys
from argparse import ArgumentParser
from collections import Counter
from pathlib import Path
from shutil import move
from statistics import median
from subprocess import PIPE, run

verify_packages = ["aizu_online_judge", "library_checker"]

# Generates about 12 GB of test data.
excluded_verify_tests = {
    (
        "library_checker",
        "convolution::convolution_mod_large::verify_convolution_mod_large",
    ),
}


def cargo_verify(package: str, name: str):
    res = run(
        [
            "cargo",
            "test",
            "--package",
            package,
            "--lib",
            "--release",
            name,
            "--",
            "--ignored",
            "--exact",
            "--nocapture",
        ],
        check=False,
    )
    if res.returncode:
        print(f"::error::verify failed `{name}`")
    return res.returncode == 0


def verify_list():
    for package in verify_packages:
        command = [
            "cargo",
            "test",
            "--package",
            package,
            "--lib",
            "--quiet",
            "--release",
            "--",
            "--list",
            "--ignored",
        ]
        res = run(command, stdout=PIPE, check=True)
        for s in res.stdout.splitlines():
            name = s.split()[0][:-1].decode("utf-8")
            if (package, name) not in excluded_verify_tests:
                yield (package, name)


def distribute(weights, size):
    jobs = [[] for _ in range(size)]
    loads = [0] * size
    # Longest processing time first, with deterministic ties across runners.
    for test in sorted(weights, key=lambda test: (-weights[test], test)):
        i = loads.index(min(loads))
        jobs[i].append(test)
        loads[i] += weights[test]
    return jobs


def benchmark_filter(nth, size):
    # Keep all comparisons in a Criterion group on the same runner.
    counts = Counter(
        name.removesuffix(": benchmark").split("/", 1)[0]
        for name in sys.stdin.read().splitlines()
        if name.endswith(": benchmark")
    )
    groups = distribute(counts, size)[nth]
    if not groups:
        sys.exit("No Criterion benchmark groups assigned")
    return "^(" + "|".join(map(re.escape, groups)) + ")(/|$)"


def cache_plan(jobs, nth):
    root = Path(os.environ["XDG_CACHE_HOME"]) / "competitive-library"
    repo = root / "library-checker-problems"
    sys.path.insert(0, str(repo))
    from generate import Problem

    # Multiple implementations of a problem can run in different jobs.
    owners = {}
    problems = {}
    for i, tests in enumerate(jobs):
        for package, name in tests:
            category, problem, _ = name.split("::")
            owner = owners.setdefault((package, problem), i)
            if i == nth:
                problems[package, category, problem] = owner == nth

    entries = []
    for (package, category, problem), save in problems.items():
        if package == "library_checker":
            path = repo / category / problem
            version = Problem(repo, path).problem_version()
            key = f"lc-{problem}-{version}"
        else:
            path = root / "aizu-online-judge" / problem.upper()
            key = f"aoj-{problem.upper()}"
        entries.append({"key": key, "path": str(path), "save": save})
    return entries


def arrange_artifacts():
    res = run(
        ["git", "ls-files", "-o", "--", ":(glob)crates/**/*.md"],
        stdout=PIPE,
        check=True,
    )
    artifact = Path("artifact")
    artifact.mkdir(exist_ok=True)
    for s in res.stdout.split():
        target = artifact / Path(s.decode("utf-8"))
        target.parent.mkdir(parents=True, exist_ok=True)
        move(s.decode("utf-8"), target)


def main():
    parser = ArgumentParser()
    parser.add_argument("nth", type=int)
    parser.add_argument("size", type=int)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--cache-plan", action="store_true")
    mode.add_argument("--benchmark-filter", action="store_true")
    args = parser.parse_args()
    if not 0 <= args.nth < args.size:
        parser.error("expected 0 <= nth < size")

    if args.benchmark_filter:
        print(benchmark_filter(args.nth, args.size))
        return

    timings = json.loads(os.environ.get("VERIFY_TIMINGS") or "{}")
    unknown = median(timings.values()) if timings else 0
    # Each cargo test invocation adds about 100 ms, even for tiny cases.
    weights = {
        test: timings.get("::".join(test), unknown) + 100 for test in verify_list()
    }
    jobs = distribute(weights, args.size)

    if args.cache_plan:
        print(json.dumps(cache_plan(jobs, args.nth)))
    else:
        success = True
        for package, name in jobs[args.nth]:
            if not cargo_verify(package, name):
                success = False

        arrange_artifacts()
        if not success:
            sys.exit(1)


if __name__ == "__main__":
    main()
