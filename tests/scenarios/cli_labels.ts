const labels: string[] = [];
for (const raw of process.argv.slice(2)) {
    const label = raw.trim().toLowerCase();
    if (label === "" || labels.includes(label)) {
        continue;
    }
    labels.push(label);
}
console.log(labels.join(","));
