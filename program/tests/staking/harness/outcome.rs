//! What a transaction must have given.

use super::*;

/// What sending a transaction gave: its logs and cost, or the error code with the logs
/// for when a test fails.
pub type Outcome = Result<TransactionMetadata, (u32, String)>;

/// The number the program gives this error.
pub fn code(e: StakingError) -> u32 {
    e.into()
}

/// The transaction must have been refused.
///
/// - `result`: what sending it gave.
/// - `want`: the error number.
#[track_caller]
pub fn fails(result: Outcome, want: u32) {
    match result {
        Ok(_) => panic!("succeeded, want error {want}"),
        Err((got, text)) => assert_eq!(got, want, "{text}"),
    }
}

/// The transaction must have written this event, exactly.
///
/// - `meta`: what sending it gave.
/// - `event`: one of the program's events.
#[track_caller]
pub fn emitted(meta: &TransactionMetadata, event: impl Event) {
    logged(meta, &event.data());
}

/// The same for the event's bytes.
#[track_caller]
pub fn logged(meta: &TransactionMetadata, event: &[u8]) {
    let want = format!("Program data: {}", base64(event));
    assert!(meta.logs.contains(&want), "no {want} in {:#?}", meta.logs);
}

/// As the log shows an event's bytes.
fn base64(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let mut b = [0u8; 3];
        b[..chunk.len()].copy_from_slice(chunk);
        let n = u32::from_be_bytes([0, b[0], b[1], b[2]]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
