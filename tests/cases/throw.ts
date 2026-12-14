// exit: 1
function need(n: number): number {
    if (n < 0) {
        throw new Error(`negative: ${n}`);
    }
    return n;
}
console.log(need(2));
console.log(need(-1));
console.log("unreachable");
