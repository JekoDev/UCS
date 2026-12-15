use uc_core::TestSuite;

pub fn execute(suite: &TestSuite, test: Option<&str>, steps: u64) -> Result<i32, String> {
    if test.is_some_and(|name| !suite.cases().iter().any(|case| case.name == name)) {
        return Err("unknown @test function for selected target".into());
    }
    let mut out = std::io::stdout().lock();
    match uc_core::interpret(suite, test, steps, &mut out, &|| None) {
        Ok(()) => Ok(0),
        Err((span, message)) => {
            let (path, span) = suite.location(span);
            eprintln!(
                "{}:{}:{}: UC runtime error: {}",
                path, span.start.line, span.start.column, message
            );
            Ok(1)
        }
    }
}
