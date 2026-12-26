//! Changing the link in the RAM mint's metadata, and nothing else of it.

use super::*;

/// An allowed link of this many bytes.
fn link(len: usize) -> String {
    format!("{:x<len$}", staking::RAM_URI_START)
}

/// All of the RAM mint's metadata.
fn metadata(env: &Env) -> TokenMetadata {
    let data = env.svm.get_account(&ram_key()).unwrap().data;
    let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
    mint.get_variable_len_extension().unwrap()
}

/// The RAM mint without its metadata: supply, decimals, authorities and the pointer.
fn rest_of_mint(env: &Env) -> (MintState, Vec<ExtensionType>, MetadataPointer) {
    let data = env.svm.get_account(&ram_key()).unwrap().data;
    let mint = StateWithExtensions::<MintState>::unpack(&data).unwrap();
    let pointer = *mint.get_extension::<MetadataPointer>().unwrap();
    (mint.base, mint.get_extension_types().unwrap(), pointer)
}

/// Every allowed length, up and down again. One of them would give the mint the length of a
/// multisig account, which Token-2022 avoids by adding 2 bytes.
#[test]
fn only_the_link_changes_and_the_authority_pays_the_rent_once() {
    let mut env = Env::ready(Kind::Legacy);
    env.minter(3 * RAM);
    let authority = env.deployer.insecure_clone();
    let (rest, old) = (rest_of_mint(&env), metadata(&env));
    let config = env.svm.get_account(&config_key()).unwrap().data;
    assert_eq!(old.uri, staking::RAM_URI);

    let shortest = staking::RAM_URI_START.len();
    for len in (shortest..=100)
        .chain((shortest..=100).rev())
        .chain([100, 100])
    {
        let mint = env.svm.get_account(&ram_key()).unwrap();
        let before = env.lamports(&authority.pubkey());
        let fee = env.set_ram_uri(&link(len)).unwrap().fee;

        let changed = env.svm.get_account(&ram_key()).unwrap();
        let rent = env
            .svm
            .minimum_balance_for_rent_exemption(changed.data.len());
        assert_eq!(changed.lamports, rent.max(mint.lamports), "{len}");
        let paid = changed.lamports - mint.lamports;
        assert_eq!(env.lamports(&authority.pubkey()), before - paid - fee);
        let want = TokenMetadata {
            uri: link(len),
            ..old.clone()
        };
        assert_eq!(metadata(&env), want);
        assert_eq!(rest_of_mint(&env), rest);
    }
    assert_eq!(env.svm.get_account(&config_key()).unwrap().data, config);
    env.minter(RAM);
    assert_eq!(env.ram_supply(), 4 * RAM);
}

#[test]
fn links_elsewhere_or_too_long_are_refused() {
    let mut env = Env::ready(Kind::Legacy);
    let before = env.svm.get_account(&ram_key()).unwrap();
    for bad in [
        "",
        "https://blackwall.fund",
        "http://blackwall.fund/ram.json",
        "HTTPS://blackwall.fund/ram.json",
        " https://blackwall.fund/ram.json",
        "https://blackwall.fund.example.com/ram.json",
        "https://blackwall.fund@example.com/ram.json",
        "https://example.com/https://blackwall.fund/ram.json",
    ] {
        fails(env.set_ram_uri(bad), code(StakingError::BadUriStart));
    }
    for len in [101, 500] {
        fails(env.set_ram_uri(&link(len)), code(StakingError::UriTooLong));
    }
    // It is bytes that count, not letters.
    let wide = link(98) + "\u{e9}\u{e9}";
    assert_eq!(wide.chars().count(), 100);
    fails(env.set_ram_uri(&wide), code(StakingError::UriTooLong));
    assert_eq!(env.svm.get_account(&ram_key()).unwrap(), before);
}

/// Not a stranger, nor the last authority once the role has moved.
#[test]
fn only_the_authority_changes_the_link_paused_or_not() {
    let mut env = Env::ready(Kind::Legacy);
    let (old, new) = (env.deployer.insecure_clone(), env.wallet());
    fails(env.set_ram_uri_as(&new, ram_key(), &link(30)), HAS_ONE);
    env.pause(true);
    env.set_ram_uri(&link(40)).unwrap();
    assert_eq!(metadata(&env).uri, link(40));
    assert!(env.config().paused);

    let new_authority = new.pubkey();
    env.admin(&old, ProposeAuthority { new_authority }).unwrap();
    env.accept(&new).unwrap();
    fails(env.set_ram_uri(&link(50)), HAS_ONE);
    env.set_ram_uri_as(&new, ram_key(), &link(50)).unwrap();
}

/// The config PDA may also update the metadata of every lock's NFT, so this matters.
#[test]
fn no_other_mint_can_be_renamed() {
    let mut env = Env::ready(Kind::Token2022);
    let user = env.minter(RAM);
    let authority = env.deployer.insecure_clone();
    let nft = nft_key(&user.pk(), 0);
    let fake = env.copy_nft(&user, &nft).0;
    for mint in [nft, fake, env.mint] {
        let before = env.svm.get_account(&mint).unwrap();
        fails(env.set_ram_uri_as(&authority, mint, &link(40)), SEEDS);
        assert_eq!(env.svm.get_account(&mint).unwrap(), before);
    }
}

#[test]
fn an_authority_without_sol_for_the_rent_changes_nothing() {
    let mut env = Env::ready(Kind::Legacy);
    let authority = env.deployer.insecure_clone();
    let before = env.svm.get_account(&ram_key()).unwrap();
    let mut wallet = env.svm.get_account(&authority.pubkey()).unwrap();
    // Enough for the fee and to stay open, but not to pay for a longer mint too.
    wallet.lamports = env.svm.minimum_balance_for_rent_exemption(0) + 5_000;
    env.svm.set_account(authority.pubkey(), wallet).unwrap();
    assert!(env.set_ram_uri(&link(100)).is_err());
    assert_eq!(env.svm.get_account(&ram_key()).unwrap(), before);
}

#[test]
fn the_longest_link_fits_the_default_compute_budget() {
    let mut env = Env::ready(Kind::Legacy);
    let used = env.set_ram_uri(&link(100)).unwrap().compute_units_consumed;
    println!("set_ram_uri: {used} compute units");
    assert!(used < 200_000, "{used}");
}
