// error: `swap()` assigns `xs` a new array before this push
let xs = [1];
function swap(): number { xs = [3]; return 7; }
xs.push(swap());
