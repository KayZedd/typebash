import { $, env } from "typebash";

const services = ["api", "worker", "frontend"];
const registry = env.require("REGISTRY");
const tag = env.get("TAG", "latest");

function image(service: string): string {
    return `${registry}/${service}:${tag}`;
}

for (const service of services) {
    console.log(`building ${image(service)}`);
    $`echo docker build -t ${image(service)} ./${service}`;
}

const pushed = $`echo ${services} | wc -w`.trim();
console.log(`${pushed} images for ${registry}`);
