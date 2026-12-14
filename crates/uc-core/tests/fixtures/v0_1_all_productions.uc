// Valid v0.1 syntax across declarations, statements, calls, and expressions.
fn identity(value: Int) -> Int {
    return value;
}

fn join(left: String, right: String) -> String {
    return left + right;
}

fn comparisons(a: Int, b: Int) -> Bool {
    let less = a < b;
    let less_equal = a <= b;
    let greater = a > b;
    let greater_equal = a >= b;
    let equal = a == b;
    let different = a != b;
    return less || less_equal && greater || greater_equal && equal || different;
}

fn arithmetic(a: Int, b: Int) -> Int {
    return (a + b) - (a * b / b % b);
}

fn noop() {
    return;
}

fn main() -> Unit {
    let count: Int = 3;
    var index = -count;
    let enabled: Bool = !false && (index < count) || false;
    let label: String = join("UC", "!");
    let same_label = label == "UC!";

    if (enabled && same_label) {
        print(label);
    } else {
        print(false);
    }

    while (index < count) {
        index = index + 1;
        identity(index);
    }

    if (false) {
        noop();
    }

    print(arithmetic(count, count));
    print(comparisons(count, count));
}
