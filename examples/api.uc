@api("/api/greeting")
fn greet(name: String) -> String {
    return "Hello, " + name;
}

@api("/api/status")
fn status() -> String {
    return "ready";
}

@api("/api/people/full-name")
fn full_name(first: String, last: String) -> String {
    return first + " " + last;
}

fn main() {
    print(greet("UC"));
}
