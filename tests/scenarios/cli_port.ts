function validPort(value: string): boolean {
    if (value.length < 1 || value.length > 5 || value.startsWith("0")) {
        return false;
    }
    for (let i = 0; i < value.length; i++) {
        if (!"0123456789".includes(value.charAt(i))) {
            return false;
        }
    }
    return Number(value) <= 65535;
}

const ports = process.argv.slice(2);
if (ports.length !== 1) {
    console.error("usage: port NUMBER");
    process.exit(64);
}
if (!validPort(ports[0])) {
    console.error("invalid port");
    process.exit(65);
}
console.log(ports[0]);
