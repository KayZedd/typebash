// error: the right side may assign this array a new value
let xs = [1];
function swap(): number { xs = [3]; return 7; }
xs[0] = swap();
