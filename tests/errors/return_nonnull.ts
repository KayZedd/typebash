// error: returning this array would copy it in bash
function same(v: number[]): number[] { return v.length ? (v!) : []; }
console.log(same([1]).length);
