fn numbers(label: String) -> Array<Int> {
    print(label);
    return [1, 2, 3];
}

fn main() {
    let empty: Array<String> = [];
    assert(empty == []);
    assert(([]) == empty);
    assert([] != [""]);
    assert([0.0, -0.0] == [-0.0, 0.0]);
    assert([true, false] != [false, true]);
    assert(["🦊", "🌿"] == ["🦊", "🌿"]);
    assert(["é"] != ["é"]);
    assert([1, 2] != [1, 2, 3]);
    assert([9007199254740992] != [9007199254740993]);
    assert(numbers("left") == numbers("right"));
    let values = [1, 2];
    var other = values;
    assert(values == other);
    other = [2, 1];
    assert(!(other == values));
    assert(values[0] == 1);
    print("ok");
}
