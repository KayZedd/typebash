// exit: 1
const xs: number[] = [];
let i = 0;
xs[0] = 5;
xs[i + 1] = 6;
xs[xs.length] = 7;
xs[1]++;
xs[2] += 10;
console.log(xs.join(","));
xs[3] += 1;
