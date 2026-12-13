import { restoreCache } from "@actions/cache";
import { info, saveState, warning } from "@actions/core";
import { createHash } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

const problems = JSON.parse(readFileSync(join(process.env.RUNNER_TEMP, "problems.json")));
const missing = [];

async function restore({ key, path, save }) {
    const paths = [join(path, "in"), join(path, "out")];
    const checker = join(path, "checker");
    const libraryChecker = key.startsWith("lc-");
    if (libraryChecker) {
        paths.push(checker);
        key += `-${process.env.ImageOS}-${process.env.RUNNER_ARCH}`;
    } else {
        const id = basename(path);
        let header;
        try {
            const response = await fetch(`https://judgedat.u-aizu.ac.jp/testcases/${id}/header`, {
                signal: AbortSignal.timeout(5000),
            });
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            header = await response.text();
            if (JSON.parse(header).problemId !== id) throw new Error("unexpected problem ID");
        } catch (error) {
            warning(`Skipping cache for ${id}, verify will retry the download: ${error}`);
            return;
        }
        mkdirSync(path, { recursive: true });
        writeFileSync(join(path, "header.json"), header);
        key += "-" + createHash("sha256").update(header).digest("hex");
    }

    key = "testcases-v1-" + key.toLowerCase();
    if ((await restoreCache(paths, key)) !== key) {
        // A failed extraction may have left incomplete files behind.
        for (const dir of paths) rmSync(dir, { recursive: true, force: true });
        if (save) missing.push({ key, paths });
        return;
    }
    if (libraryChecker) {
        // generate.py compares mtimes against the freshly cloned sources.
        const now = new Date();
        for (const dir of paths.slice(0, 2)) {
            for (const file of readdirSync(dir)) utimesSync(join(dir, file), now, now);
        }
        utimesSync(checker, now, now);
    }
}

async function worker() {
    while (problems.length) await restore(problems.shift());
}

await Promise.all(Array.from({ length: 3 }, worker));
info(`Saving ${missing.length} missing problem caches after successful verification`);
saveState("missing", missing);
