fn main() {
    let text = "A🌱é";
    var count = 0;
    for scalar in text {
        print(scalar);
        count = count + 1;
    }
    print(count == length(text));
}
