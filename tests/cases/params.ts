// Array parameters refer to the caller's arrays, whatever names the caller uses.
function pair(a: string[], b: string[]): string {
    return `${a.join()} ${b.join()}`;
}

function scaled(n: number, xs: number[]): number[] {
    const out: number[] = [];
    for (const x of xs) out.push(x * n);
    return out;
}

function caller(): void {
    const b = ["B1", "B2"];
    const a = ["A"];
    console.log(pair(b, a), pair(a, a));
    const n = [7, 8];
    const xs = scaled(2, n);
    console.log(xs.join(), n.join());
    let copy = [...xs];
    copy.push(0);
    console.log(copy.length, xs.length);
}

caller();
console.log(pair([], ["z"]), scaled(3, []).length);
