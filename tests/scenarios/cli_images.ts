import { env } from "typebash";

const registry = env.get("REGISTRY", "localhost:5000");
const tag = process.env.TAG ?? "latest";
if (tag === "") {
    throw new Error("empty image tag");
}
for (const image of process.argv.slice(2)) {
    console.log(`${registry}/${image}:${tag}`);
}
