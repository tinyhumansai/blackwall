//! Checks of the program that no transaction can reach, because Anchor or a token program
//! refuses the same thing earlier. They still have to refuse it themselves, so that nothing
//! depends on that. The file is the program's own, compiled into this test.

// Where the file looks for them.
use staking::{StakingError, TINY_DECIMALS};

#[path = "../../src/checks/tiny_mint.rs"]
mod tiny_mint;

use anchor_lang::prelude::{AccountInfo, Pubkey};
use anchor_spl::token_2022::spl_token_2022::{self, extension::ExtensionType};

/// Where the list of extensions begins, after the mint, some zeros and the kind of account.
const EXTENSIONS: usize = 166;

/// The bytes of a mint without authorities, with 6 decimals and one empty extension.
fn mint(extension: u16) -> Vec<u8> {
    let mut data = vec![0; EXTENSIONS + 4];
    data[44] = TINY_DECIMALS;
    // Initialized, and a mint.
    data[45] = 1;
    data[EXTENSIONS - 1] = 1;
    data[EXTENSIONS..][..2].copy_from_slice(&extension.to_le_bytes());
    data
}

/// What `check_mint` says about an account with these bytes, as the number of its error.
fn check(data: &mut [u8]) -> Result<(), u32> {
    let (key, owner, mut lamports) = (Pubkey::new_unique(), spl_token_2022::ID, 1);
    let account = AccountInfo::new(&key, false, false, &mut lamports, data, &owner, false);
    number(tiny_mint::check_mint(&account))
}

fn number(result: anchor_lang::Result<()>) -> Result<(), u32> {
    result.map_err(|error| match error {
        anchor_lang::error::Error::AnchorError(error) => error.error_code_number,
        other => panic!("not one of the program's errors: {other}"),
    })
}

#[test]
fn what_is_no_mint_at_all_is_not_tiny() {
    let unsupported = Err(StakingError::UnsupportedMint.into());
    let good = mint(ExtensionType::TokenGroup as u16);
    // Nothing, too short, not initialized, and a token account.
    assert_eq!(check(&mut []), unsupported);
    assert_eq!(check(&mut good[..81].to_vec()), unsupported);
    for (at, byte) in [(45, 0), (EXTENSIONS - 1, 2)] {
        let mut bad = good.clone();
        bad[at] = byte;
        assert_eq!(check(&mut bad), unsupported, "byte {at}");
    }
}

/// Token-2022 may get extensions that this program has never heard of.
#[test]
fn an_extension_with_an_unknown_number_is_refused() {
    let unsupported = Err(StakingError::UnsupportedMint.into());
    assert_eq!(check(&mut mint(ExtensionType::TokenGroup as u16)), Ok(()));
    for unknown in [1_000, u16::MAX] {
        assert_eq!(check(&mut mint(unknown)), unsupported, "{unknown}");
    }
}
