// error: `edit()` changes `xs` and `swap()` assigns it a new array
let xs = [1, 2];
function edit(): number { xs[0] = 5; return 0; }
function swap(): number { xs = [3]; return 0; }
console.log(xs[edit() + swap()]);
