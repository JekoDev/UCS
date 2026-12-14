fn select(values: Array<Int>, index: Int) -> Int {
    return values[index];
}

fn main() {
    let names: Array<String> = ["Maple", "Fern"];
    let counts: Array<Int> = [3, 5, 8];
    let empty: Array<Int> = [];

    print(names[1]);
    print(select(counts, 0));
    print(length(empty));
}
