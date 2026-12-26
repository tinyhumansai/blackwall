//! What the prover checks. Each rule runs a real handler of the program, on accounts
//! with any contents that `initialize` and earlier instructions could have left.

use anchor_lang::prelude::*;
use cvlr::prelude::*;

/// Ends the run: the transaction failed, so nothing happened.
#[inline(always)]
pub fn failed() -> ! {
    cvlr_assume!(false);
    loop {}
}

/// An error without its text. It doesn't end the run yet: `ok_or(error.into())` makes one
/// even when all is well.
impl From<crate::StakingError> for Error {
    #[inline(always)]
    fn from(error: crate::StakingError) -> Error {
        ProgramError::Custom(error as u32).into()
    }
}

/// Anchor's `require!`, without the text of the error.
macro_rules! go_on_if {
    ($condition:expr, $($error:tt)*) => {
        if !($condition) {
            crate::rules::failed();
        }
    };
}

/// Anchor's `error!`, which only makes an error here to return it.
macro_rules! stop {
    ($($error:tt)*) => {{
        let error: anchor_lang::error::Error = crate::rules::failed();
        error
    }};
}

mod accounts;
mod admin;
mod burn;
mod stake;
mod withdraw;
