// exit: 1
const xs: number[] = [1];
xs.pop();
xs.pop();
(xs.pop());
console.log(xs.length);
xs.push(4);
console.log(xs.pop(), xs.length);
const v = xs.pop();
console.log(v);
