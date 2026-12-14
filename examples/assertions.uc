/// Check the number of Unicode scalars and the final character.
fn check_text(text: String) {
    assert(length(text) == 2, "Expected two Unicode scalars");
    assert(text[1] == "🌱");
}

fn main() {
    check_text("A🌱");
    print("Checks passed");
}
