let x = 2;
console.log(-(-x), x);
function f(y: number): number { return -(-y) + - -y - -y - (-(-(-y))); }
console.log(f(3), x, x - -x, x+ +x, String(-0), `${-0}`, -(-0));
