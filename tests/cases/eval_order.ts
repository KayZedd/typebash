let count = 0;
let log = "a";
const items: number[] = [1];
function next(): number {
    count++;
    log += "!";
    items.push(count);
    return count;
}
function viaNext(): number {
    return next() * 10;
}
console.log(count, next());
console.log(`${log}-${viaNext()}-${log}`);
const total = count + viaNext() + count;
console.log(total);
count += next();
console.log(count);
log += `${next()}`;
console.log(log);
console.log(items.length, next(), items.length);
const copy = [...items, next(), ...items];
console.log(copy.join(","));
console.log(items[0] + next());
function pure(n: number): number {
    return n + 1;
}
let x = 1;
console.log(x, pure(x));
items.push(next());
console.log(items.join(","));
