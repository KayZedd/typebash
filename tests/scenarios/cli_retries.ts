import { env } from "typebash";

const mode = env.get("RETRY_MODE", "normal");
let delay = mode === "fast" ? 1 : 4;
let elapsed = 0;
for (let attempt = 1; attempt <= 4; attempt++) {
    elapsed += delay;
    console.log(`retry ${attempt} at ${elapsed}s`);
    delay = Math.min(delay * 2, 10);
}
