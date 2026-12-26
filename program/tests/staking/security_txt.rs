//! The contact that explorers and security researchers read from the program's own file.

const START: &str = "=======BEGIN SECURITY.TXT V1=======\0";
const END: &str = "=======END SECURITY.TXT V1=======\0";

/// The fields in the built file, as name and value in turn.
fn fields() -> Vec<String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../target/deploy/staking.so");
    let program = std::fs::read(path).expect("build the program first");
    let file = String::from_utf8_lossy(&program);
    let (_, rest) = file
        .split_once(START)
        .expect("the program has no security.txt");
    let (text, _) = rest.split_once(END).expect("the security.txt has no end");
    text.split_terminator('\0').map(String::from).collect()
}

#[test]
fn the_program_says_where_to_report_a_problem() {
    assert_eq!(
        fields(),
        [
            "name",
            "Blackwall",
            "project_url",
            "https://blackwall.fund",
            "contacts",
            "email:security@tinyhumans.ai",
            "policy",
            "https://blackwall.fund/docs/security",
        ]
    );
}
