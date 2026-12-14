fn main() {
    for value in [1, 2, 3, 4, 5] {
        if (value == 2) { continue; }
        if (value == 5) { break; }
        print(value);
    }

    for outer in [1, 2, 3] {
        var inner = 0;
        while (inner < 3) {
            inner = inner + 1;
            if (inner == 2) { continue; }
            if (outer == 2) { break; }
            print(outer * 10 + inner);
        }
    }
}
