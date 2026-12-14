const ins = ["0xF", "0Xff", "  -0x1A", "12px", "  +42", "-0", "007", "1e3", "ff", "101", "Z9"];
for (const s of ins) {
  const out: string[] = [];
  if (s !== "Z9") out.push(`${parseInt(s, 16)}`);
  if (s !== "ff" && s !== "Z9") {
    out.push(`${parseInt(s)}`, `${parseInt(s, 10)}`, `${parseInt(s, 0)}`);
  }
  if (s === "101") out.push(`${parseInt(s, 2)}`, `${parseInt(s, 36)}`);
  if (s === "Z9") out.push(`${parseInt(s, 36)}`);
  console.log(s, out.join(" "));
}
