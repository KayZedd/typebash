const jobs = process.argv.slice(2);
for (let offset = 0; offset < jobs.length; offset += 3) {
    const batch = jobs.slice(offset, offset + 3);
    const sequence = Math.trunc(offset / 3) + 1;
    console.log(`${sequence}: ${batch.join(", ")}`);
}
