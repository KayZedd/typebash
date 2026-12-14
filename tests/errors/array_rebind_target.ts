// error: the right side changes this array
let xs = [1];
function swap(): number { xs = [3]; return 7; }
xs[0] = swap();
