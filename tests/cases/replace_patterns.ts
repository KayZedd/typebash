const e = "";
const d = "$";
const subs = ["$&", "$$", "$`", "$'", "[$&|$`|$'|$$|$1|$<n>|$]", "plain", "", "a&b", "\\\\", "$$$&"];
const inputs = ["", "a", "ab*a", "xa?ay", "aaa"];
const pats = ["", "a", "*", "a?", "aa", "zz"];
for (const s of inputs) {
  for (const p of pats) {
    for (const r of subs) {
      console.log(`${s}|${p}|${r} => ${s.replace(p, r)} / ${s.replaceAll(p, r)}`);
    }
  }
}
console.log("a".replace("", "x"), "a".replaceAll("", "x"), "ab".replace("a", "[$&]"), "ab".replace("a", "$$"), "a-b".replaceAll("-", "&"), "x".replace(e, d));
