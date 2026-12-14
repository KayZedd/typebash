// error: `reset()` both changes `xs` and assigns it a new array
let xs: number[] = [1];
function reset(p: number[]): void {
    p.push(2);
    xs = [];
}
reset(xs);
