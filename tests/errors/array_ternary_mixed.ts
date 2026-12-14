// error: both branches must have the same type
const a = [1];
const b = a.length > 0 ? [...a] : ["x"];
