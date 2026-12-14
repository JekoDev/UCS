model Product {
    name: String
    tags: Array<String>
}

fn main() {
    let draft = Product("Maple", ["new"]);
    let key = dbInsert("Product", draft);
    let saved = dbGet("Product", key);
    let revised = Product(saved.name, ["ready"]);
    dbUpdate("Product", key, saved, revised);
    assert(dbGet("Product", key) == revised);
    dbDelete("Product", key, revised);
}
