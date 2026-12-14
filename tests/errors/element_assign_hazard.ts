// error: the right side calls a function that changes this array
const xs: number[] = [1, 2];
function grow(): number {
  xs.push(3);
  return 1;
}
xs[0] += grow();
