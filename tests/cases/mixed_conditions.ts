const flag = true;
const n = 0;
const s = "x";
if (flag && n) { console.log("no"); } else { console.log("ok1"); }
if (!(s && n) && (flag || s)) { console.log("ok2"); }
while (n && flag) { console.log("no"); }
console.log(flag && s ? "ok3" : "no");
