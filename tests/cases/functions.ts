let calls = 0;
const i = 100;

function fib(n: number): number {
    calls++;
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}

function greet(who: string, loud: boolean): string {
    const msg = `hi ${who}`;
    return loud ? msg.toUpperCase() + "!" : msg;
}

function sum(xs: number[]): number {
    let total = 0;
    for (const x of xs) total += x;
    return total;
}

function evens(limit: number): number[] {
    const out: number[] = [];
    for (let i = 0; i < limit; i += 2) out.push(i);
    return out;
}

function isEven(n: number): boolean {
    return n % 2 === 0;
}

function shout(): void {
    console.log("i is still", i);
}

function count(i: number): void {
    // The parameter shadows the global `i`, which shout() must still see.
    shout();
    console.log("param", i);
}

function first(xs: string[], ys: string[]): string {
    return xs[0] + ys[ys.length - 1];
}

console.log(fib(10), calls);
console.log(greet("bob", false), greet("amy", true));
const ev = evens(9);
console.log(ev.join(","), sum(ev), sum([1, 2, 3]));
console.log(isEven(4), isEven(7));
if (isEven(sum(evens(5)))) console.log("even sum");
count(5);
const xs = ["a", "b"];
console.log(first(xs, ["c", "d"]), first(["e"], xs));
console.log(fib(fib(5)) + fib(3));
