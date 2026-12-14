fn greet(name: String) {
    print("Hello, " + name);
}

fn main() {
    let count: Int = 2;
    var index = 0;
    while (index < count) {
        greet("LeafyPaw");
        index = index + 1;
    }
}
