fn main() {
    print(length("A🦊é")); // 3 Unicode scalar values
    print(length("é")); // the letter and combining accent count separately
    print(length("👩‍💻")); // 3 scalars, though it renders as one emoji
}
