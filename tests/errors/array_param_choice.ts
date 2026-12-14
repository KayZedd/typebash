// error: `add()` changes this array, so pass an array variable, not a choice between arrays
function add(p: number[]): void {
    p.push(1);
}
const a = [1];
const b = [2];
add(a.length > 0 ? a : b);
