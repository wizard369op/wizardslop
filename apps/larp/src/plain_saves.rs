//! `LARP_PLAIN_SAVES=1` (off by default): the title neither writes its
//! story saves encrypted nor asks the ones it loads to be, so a story save
//! made elsewhere (one from another console, unpacked and repacked as an
//! Xbox `ASAV` container by `scripts/import-save.py`) loads. Encrypted saves
//! made without it do not load with it: keep such a run's saves in a data
//! folder of their own (`VICTORY_DATA_DIR`).
//!
//! The title asks one function whether a save of a given kind is encrypted
//! (title+0x28d0d60: `dec ecx; test ecx, 0xfffffff7; sete al; ret`, true for
//! the kinds 1 and 9). In the prepared copy it answers no (`xor eax, eax;
//! ret`); the game's files are never changed. Credit: the ztrx PS5 save
//! importer (LilBigJP/ztrx-ps5-save-import, GPL-3.0), which found the
//! function and its bytes.

use anyhow::{Context, Result, ensure};
use larp_loader::PreparedImage;

/// The function that says whether a save is encrypted.
const ENCRYPTED: u32 = 0x028d_0d60;
/// Its code in the retail build: the patch is refused if it is anything else.
const STOCK: [u8; 12] = [0xff, 0xc9, 0xf7, 0xc1, 0xf7, 0xff, 0xff, 0xff, 0x0f, 0x94, 0xc0, 0xc3];
/// `xor eax, eax; ret`, the rest as it was.
const PLAIN: [u8; 3] = [0x31, 0xc0, 0xc3];

/// Whether the run asks for it.
pub(super) fn requested() -> bool {
    std::env::var_os("LARP_PLAIN_SAVES").is_some_and(|v| v == "1")
}

/// Patches the prepared copy, after checking the function's bytes.
pub(super) fn prepare(image: &mut PreparedImage) -> Result<()> {
    let offset = image
        .info
        .rva_to_file_offset(ENCRYPTED)
        .context("LARP_PLAIN_SAVES: the save-encryption function is not in the file")? as usize;
    let code = image
        .bytes
        .get_mut(offset..offset + STOCK.len())
        .context("LARP_PLAIN_SAVES: the save-encryption function runs past the file")?;
    ensure!(
        *code == STOCK,
        "LARP_PLAIN_SAVES: unexpected code at title+{ENCRYPTED:#x} ({code:02x?}); not patching"
    );
    code[..PLAIN.len()].copy_from_slice(&PLAIN);
    println!("plain saves    title+{ENCRYPTED:#x}: story saves neither written nor read encrypted");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patch_keeps_the_functions_length_and_returns_zero() {
        let mut code = STOCK;
        code[..PLAIN.len()].copy_from_slice(&PLAIN);
        // xor eax, eax; ret: the rest is never reached.
        assert_eq!(&code[..3], [0x31, 0xc0, 0xc3]);
        assert_eq!(code.len(), STOCK.len());
    }
}
