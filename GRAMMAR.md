# UC grammar — v0.1 baseline through v0.16 JSON requests

Status: defined for the v0.1 baseline and implemented v0.2 Float, v0.3 immutable-array, v0.6 array-iteration, v0.7 loop control, v0.8 string iteration, and v0.9 assertions; v0.4 string-length and v0.5 string-indexing semantics add no grammar productions. [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md) is the authoritative document for lexical and semantic rules.

```ebnf
Source          = { Import } { FolderDirective | Model | Function } ;
Model           = "model" Identifier "{" Field { (";" | LineBreak) Field } [ ";" ] "}" ;
Field           = Identifier ":" ( ArrayElementType | "Array" "<" ArrayElementType ">" ) ;
Import          = "import" StringLiteral ";" ;
Function        = [ TargetDirective ] ( ( "@api" | "@post" ) "(" StringLiteral ")" | [ "@test" ] [ FileDirective ] ) [ "export" ] "fn" Identifier "(" [ Parameters ] ")" [ "->" Type ] Block ;
FileDirective   = "@file" "(" StringLiteral ")" ;
FolderDirective = "@folder" "(" StringLiteral ")" ;
TargetDirective = "@target" "(" Identifier ")" ;
Parameters      = Parameter { "," Parameter } ;
Parameter       = Identifier ":" Type ;
Type            = "Int" | "Float" | "Bool" | "String" | "Unit" | Identifier | "Array" "<" ArrayElementType ">" ;
ArrayElementType = "Int" | "Float" | "Bool" | "String" | Identifier ;
Block           = "{" { Statement } "}" ;

Statement       = LetDecl | VarDecl | Assignment | ReturnStmt | BreakStmt | ContinueStmt
                | IfStmt | WhileStmt | ForStmt | CallStmt ;
LetDecl         = "let" Identifier [ ":" Type ] "=" Expression ";" ;
VarDecl         = "var" Identifier [ ":" Type ] "=" Expression ";" ;
Assignment      = Identifier "=" Expression ";" ;
ReturnStmt      = "return" [ Expression ] ";" ;
BreakStmt       = "break" ";" ;
ContinueStmt    = "continue" ";" ;
IfStmt          = "if" "(" Expression ")" Block [ "else" Block ] ;
WhileStmt       = "while" "(" Expression ")" Block ;
ForStmt         = "for" Identifier "in" Expression Block ;
CallStmt        = CallExpression ";" ;
CallExpression  = Identifier "(" [ Arguments ] ")" ;
Arguments       = Expression { "," Expression } ;

Expression      = Primary { IndexSuffix | "." Identifier } | UnaryExpression | BinaryExpression ;
Primary         = Literal | Identifier | CallExpression | ArrayLiteral | "(" Expression ")" ;
ArrayLiteral    = "[" [ Arguments ] "]" ;
IndexSuffix     = "[" Expression "]" ;
Literal         = IntegerLiteral | FloatLiteral | StringLiteral | "true" | "false" ;
FloatLiteral    = Digits "." Digits [ Exponent ] | Digits Exponent ;
Exponent        = ("e" | "E") ["+" | "-"] Digits ;
Digits          = Digit { Digit } ;
Digit           = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;
```

Call expressions may appear inside larger expressions. Unary operators are `!` and `-`. Binary precedence from low to high is `||`, `&&`, equality, comparisons, addition/subtraction, multiplication/division/remainder. Binary operators associate left to right. Comparisons and equality cannot be chained. Parentheses end the inner comparison, so `(a == b) == true` compares two Boolean values.

UC Studio mirrors this grammar in `apps/uc-studio/src/uc.grammar`, generated with Lezer and used by CodeMirror for incremental syntax parsing and highlighting. Frontend tests parse the v0.1 compiler fixture and all current examples, exercise malformed-input recovery and editor changes, and check highlighting. The Rust compiler parser and semantic checker remain authoritative; the editor grammar is not a replacement for compiler validation.

Identifiers are ASCII letter or `_` followed by ASCII letters, digits, or `_`. Comments use `//` or non-nesting `/* ... */`. Strings use double quotes and the escapes defined in LANGUAGE_SPEC.md. The minimum Int value is permitted only as a unary-minus literal special case. `import` declarations must appear before every function or directive. `@folder` changes the output directory for subsequent functions in the current source; `@target(name)` marks the following function as available only for that selected backend; optional `@test` marks a test entry and precedes any `@file` directive. An optional `@file` immediately before the function overrides its folder-derived path. `export` marks a function for cross-file visibility when another source imports its file.

Array elements share a single primitive or nominal model type; array nesting and element assignment are unsupported. `for-in` requires an array and binds its element as an immutable local scoped to the body. `break` and `continue` control only the innermost active loop and require an enclosing loop. Indexing has higher precedence than unary and binary operators. Computed properties, recursive models, lambdas, and directives other than `@file`, `@folder`, `@target`, `@api`, `@post` and `@test` are not in this grammar.
