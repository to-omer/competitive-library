import { saveCache } from "@actions/cache";
import { getInput, getState, warning } from "@actions/core";
import { setTimeout as sleep } from "node:timers/promises";

// Reserve 20 of the repository's 200 uploads/minute for other jobs.
const budget = Math.floor(180 / Number(getInput("jobs", { required: true })));
const starts = [];
for (const { key, paths } of JSON.parse(getState("missing"))) {
    if (starts.length === budget) {
        const wait = starts.shift() + 60_000 - Date.now();
        if (wait > 0) await sleep(wait);
    }
    starts.push(Date.now());
    if ((await saveCache(paths, key)) < 0) warning(`Could not save ${key}`);
}
