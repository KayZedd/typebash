// error: is not supported in a for loop update
let o = "";
for (let n = 1; n < 9; n ||= 3) { o += "x"; break; }
