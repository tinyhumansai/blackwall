//! Facts about the token programs that the models rely on. `tests/models.rs` checks them.

/// How long the mint of a lock's NFT is, before its name goes in: a mint, the pointer to its
/// metadata, the pointer to its membership, and the authority that may close it.
pub const NFT_LEN: usize = 338;

/// An associated token account under Token-2022: with the byte that says what it is, and the
/// extension that its owner can't change.
pub const ATA_LEN: usize = 170;
