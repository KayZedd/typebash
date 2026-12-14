const nums: number[] = [];
nums.push(3, 1);
nums.push(4);
console.log(nums.length, nums.join(" "));
nums[1] = 10;
nums[0] += 5;
nums[2]++;
console.log(nums.join());
const last = nums.pop();
console.log(last, nums.length);
const names = ["ann", "bob with space", "cy"];
const more = [...names, "dee", ...names.slice(1, 2)];
console.log(more.length, more.join("/"));
console.log(more.includes("dee"), more.includes("zed"), more.indexOf("cy"), more.indexOf("zed"));
console.log(names.slice(-2).join("+"), names.slice().length);
let copy = [...names];
copy.push("extra");
console.log(names.length, copy.length);
let i = 0;
while (i < names.length) {
    console.log(i, names[i]);
    i++;
}
let grid: number[] = [1, 2, 3];
grid = [grid[2], grid[1], grid[0]];
console.log(grid.join(","));
