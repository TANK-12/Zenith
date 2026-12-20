//! Pure-stdlib binary & installer verification for Zenith desktop updates:
//! - Linux ELF x86-64 executables (`elf-x86_64`)
//! - Windows PE32+ x64 application binaries (`pe-x86_64`, strictly rejecting PE32)
//! - Windows Inno Setup 6.3+ x64 installers (`inno-setup-x64`, validating CRC-checked
//!   `rDlPtS` offset tables, Authenticode bounds, Setup1/Setup0/SetupEXE CRCs,
//!   pure-Rust LZMA1/zlib decompression of Setup0, and x64-only architecture rules)
//! - macOS Universal Mach-O binaries (`macho-universal`) and code-signature-invariant
//!   digests (`macho-code-sha256`, matching `tools/zenith-dev/zenith_dev/release.py`)
//! - macOS UDIF v4 disk images (`dmg`)
//!
//! Standard library only, zero `unsafe` code.

use crate::crypto::{self, Sha256};

const INNO_OFFSET_TABLE_ID: &[u8; 12] = b"rDlPtS\xcd\xe6\xd7{\x0b*";
const INNO_MAX_BLOCK0_OUT: usize = 4 * 1024 * 1024;
const INNO_ARCH_MAX_LEN: usize = 512;
const INNO_ARCH_MAX_TOKENS: usize = 64;
const INNO_ARCH_MAX_DEPTH: usize = 32;

const MACHO_CPU_X86_64: u32 = 0x0100_0007;
const MACHO_CPU_ARM64: u32 = 0x0100_000C;
const MACHO_MH_MAGIC_64: u32 = 0xFEED_FACF;
const MACHO_MH_EXECUTE: u32 = 2;
const MACHO_LC_SYMTAB: u32 = 0x02;
const MACHO_LC_DYSYMTAB: u32 = 0x0B;
const MACHO_LC_SEGMENT_64: u32 = 0x19;
const MACHO_LC_CODE_SIGNATURE: u32 = 0x1D;
const MACHO_LC_DYLD_INFO: u32 = 0x22;
const MACHO_LC_DYLD_INFO_ONLY: u32 = 0x8000_0022;
const MACHO_LC_FUNCTION_STARTS: u32 = 0x26;
const MACHO_LC_DATA_IN_CODE: u32 = 0x29;
const MACHO_LC_DYLIB_CODE_SIGN_DRS: u32 = 0x2A;
const MACHO_LC_DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;
const MACHO_LC_DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;

/// Verified metadata extracted from an Inno Setup 6.3+ x64 installer's `Setup0`.
#[derive(Clone, Debug)]
pub struct InnoMeta {
    /// Inno Setup version banner (e.g. `6.7.0`).
    pub inno_version: String,
    /// `AppName` from `TSetupHeader` (`str[0]`).
    pub app_name: String,
    /// `AppVersion` from `TSetupHeader` (`str[9]`).
    pub app_version: String,
    /// `ArchitecturesAllowed` from `TSetupHeader` (`str[30]`).
    pub architectures_allowed: String,
    /// `ArchitecturesInstallIn64BitMode` from `TSetupHeader` (`str[31]`).
    pub architectures_64bit: String,
    /// Decompressed `Setup0` Block0 bytes for payload-entry verification.
    pub block0: Vec<u8>,
    /// Whether a valid PE Authenticode security table was present.
    pub signed: bool,
}

/// Standard IEEE 802.3 CRC-32 (matching `zlib.crc32`).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn u16_le(data: &[u8], off: usize) -> Option<u16> {
    let sl = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

fn u32_le(data: &[u8], off: usize) -> Option<u32> {
    let sl = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

fn u64_le(data: &[u8], off: usize) -> Option<u64> {
    let sl = data.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7],
    ]))
}

fn u32_be(data: &[u8], off: usize) -> Option<u32> {
    let sl = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

fn u64_be(data: &[u8], off: usize) -> Option<u64> {
    let sl = data.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7],
    ]))
}

// ---------------------------------------------------------------------------
// Pure-Rust raw LZMA1 decoder (for Inno Setup 6 Setup0 Block0)
// ---------------------------------------------------------------------------

struct LzmaRangeDec<'a> {
    data: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
}

impl<'a> LzmaRangeDec<'a> {
    fn new(data: &'a [u8]) -> Result<Self, String> {
        if data.len() < 5 {
            return Err("truncated LZMA1 range-coder header".to_string());
        }
        if data[0] != 0 {
            return Err("invalid LZMA1 leading byte".to_string());
        }
        let code = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
        Ok(LzmaRangeDec {
            data,
            pos: 5,
            range: 0xFFFF_FFFF,
            code,
        })
    }

    fn normalize(&mut self) -> Result<(), String> {
        if self.range < 0x0100_0000 {
            let b = *self
                .data
                .get(self.pos)
                .ok_or_else(|| "truncated LZMA1 bitstream".to_string())?;
            self.pos += 1;
            self.code = (self.code << 8) | u32::from(b);
            self.range <<= 8;
        }
        Ok(())
    }

    fn decode_bit(&mut self, prob: &mut u16) -> Result<usize, String> {
        self.normalize()?;
        let p = u32::from(*prob);
        let bound = (self.range >> 11) * p;
        if self.code < bound {
            self.range = bound;
            *prob += (2048 - *prob) >> 5;
            Ok(0)
        } else {
            self.range -= bound;
            self.code -= bound;
            *prob -= *prob >> 5;
            Ok(1)
        }
    }

    fn decode_direct_bits(&mut self, count: usize) -> Result<u32, String> {
        let mut res: u32 = 0;
        for _ in 0..count {
            self.normalize()?;
            self.range >>= 1;
            res <<= 1;
            if self.code >= self.range {
                self.code -= self.range;
                res |= 1;
            }
        }
        Ok(res)
    }

    fn decode_bit_tree(&mut self, probs: &mut [u16], num_bits: usize) -> Result<usize, String> {
        let mut m = 1usize;
        for _ in 0..num_bits {
            let bit = self.decode_bit(&mut probs[m])?;
            m = (m << 1) | bit;
        }
        Ok(m - (1usize << num_bits))
    }

    fn decode_bit_tree_rev(
        &mut self,
        probs: &mut [u16],
        base: usize,
        num_bits: usize,
    ) -> Result<usize, String> {
        let mut m = 1usize;
        let mut sym = 0usize;
        for i in 0..num_bits {
            let idx = base + m;
            let p = probs
                .get_mut(idx)
                .ok_or_else(|| "LZMA1 reverse bit-tree out of bounds".to_string())?;
            let bit = self.decode_bit(p)?;
            m = (m << 1) | bit;
            sym |= bit << i;
        }
        Ok(sym)
    }
}

struct LzmaLenDec {
    choice: u16,
    choice2: u16,
    low: [[u16; 8]; 16],
    mid: [[u16; 8]; 16],
    high: [u16; 256],
}

impl LzmaLenDec {
    fn new() -> Self {
        LzmaLenDec {
            choice: 1024,
            choice2: 1024,
            low: [[1024; 8]; 16],
            mid: [[1024; 8]; 16],
            high: [1024; 256],
        }
    }

    fn decode(&mut self, rc: &mut LzmaRangeDec<'_>, pos_state: usize) -> Result<usize, String> {
        if rc.decode_bit(&mut self.choice)? == 0 {
            rc.decode_bit_tree(&mut self.low[pos_state], 3)
        } else if rc.decode_bit(&mut self.choice2)? == 0 {
            Ok(8 + rc.decode_bit_tree(&mut self.mid[pos_state], 3)?)
        } else {
            Ok(16 + rc.decode_bit_tree(&mut self.high, 8)?)
        }
    }
}

/// Decompresses an Inno Setup raw LZMA1 stream (`[props:1][dict_size:4][range_stream...]`)
/// with a strict output cap to defend against decompression bombs.
pub fn decompress_lzma1(payload: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 10 {
        return Err("truncated Inno Setup LZMA1 header".to_string());
    }
    let props = payload[0];
    if props >= 225 {
        return Err("invalid Inno Setup LZMA1 properties byte".to_string());
    }
    let lc = usize::from(props % 9);
    let lp = usize::from((props / 9) % 5);
    let pb = usize::from((props / 9) / 5);
    if lc + lp > 4 {
        return Err("unsupported Inno Setup LZMA1 lc+lp parameters".to_string());
    }
    let dict_size = u32_le(payload, 1).unwrap_or(0);
    if dict_size == 0 || dict_size > 64 * 1024 * 1024 {
        return Err(format!(
            "unsupported Inno Setup LZMA1 dict size {dict_size}"
        ));
    }

    let mut rc = LzmaRangeDec::new(&payload[5..])?;
    let mut is_match = [1024u16; 12 * 16];
    let mut is_rep = [1024u16; 12];
    let mut is_rep_g0 = [1024u16; 12];
    let mut is_rep_g1 = [1024u16; 12];
    let mut is_rep_g2 = [1024u16; 12];
    let mut is_rep0_long = [1024u16; 12 * 16];
    let mut pos_slot_dec = [[1024u16; 64]; 4];
    let mut pos_decoders = [1024u16; 115];
    let mut pos_align_dec = [1024u16; 16];
    let mut lit_probs = vec![1024u16; 0x300usize << (lc + lp)];
    let mut len_dec = LzmaLenDec::new();
    let mut rep_len_dec = LzmaLenDec::new();

    let mut out: Vec<u8> = Vec::with_capacity(4096);
    let mut state: usize = 0;
    let mut rep0: u32 = 0;
    let mut rep1: u32 = 0;
    let mut rep2: u32 = 0;
    let mut rep3: u32 = 0;
    let pb_mask = (1usize << pb) - 1;
    let lp_mask = (1usize << lp) - 1;

    loop {
        let pos_state = out.len() & pb_mask;
        if rc.decode_bit(&mut is_match[(state << 4) + pos_state])? == 0 {
            let prev_byte = out.last().copied().unwrap_or(0);
            let lit_state = ((out.len() & lp_mask) << lc) + (usize::from(prev_byte) >> (8 - lc));
            let base = lit_state * 0x300;
            let mut sym = 1usize;
            if state >= 7 {
                let dist = rep0 as usize;
                if dist >= out.len() {
                    return Err("LZMA1 matched literal distance out of range".to_string());
                }
                let mut match_byte = out[out.len() - 1 - dist];
                while sym < 0x100 {
                    let match_bit = usize::from((match_byte >> 7) & 1);
                    match_byte <<= 1;
                    let bit = rc.decode_bit(&mut lit_probs[base + ((1 + match_bit) << 8) + sym])?;
                    sym = (sym << 1) | bit;
                    if match_bit != bit {
                        break;
                    }
                }
            }
            while sym < 0x100 {
                let bit = rc.decode_bit(&mut lit_probs[base + sym])?;
                sym = (sym << 1) | bit;
            }
            if out.len() >= max_out {
                return Err("Inno Setup LZMA1 header exceeds size limit".to_string());
            }
            out.push((sym & 0xFF) as u8);
            state = if state < 4 {
                0
            } else if state < 10 {
                state - 3
            } else {
                state - 6
            };
        } else {
            let len: usize;
            if rc.decode_bit(&mut is_rep[state])? == 1 {
                if rc.decode_bit(&mut is_rep_g0[state])? == 0 {
                    if rc.decode_bit(&mut is_rep0_long[(state << 4) + pos_state])? == 0 {
                        state = if state < 7 { 9 } else { 11 };
                        len = 1;
                    } else {
                        len = 2 + rep_len_dec.decode(&mut rc, pos_state)?;
                        state = if state < 7 { 8 } else { 11 };
                    }
                } else {
                    let dist = if rc.decode_bit(&mut is_rep_g1[state])? == 0 {
                        rep1
                    } else {
                        let d = if rc.decode_bit(&mut is_rep_g2[state])? == 0 {
                            rep2
                        } else {
                            let d = rep3;
                            rep3 = rep2;
                            d
                        };
                        rep2 = rep1;
                        d
                    };
                    rep1 = rep0;
                    rep0 = dist;
                    len = 2 + rep_len_dec.decode(&mut rc, pos_state)?;
                    state = if state < 7 { 8 } else { 11 };
                }
            } else {
                rep3 = rep2;
                rep2 = rep1;
                rep1 = rep0;
                len = 2 + len_dec.decode(&mut rc, pos_state)?;
                state = if state < 7 { 7 } else { 10 };
                let pos_slot = rc.decode_bit_tree(&mut pos_slot_dec[(len - 2).min(3)], 6)?;
                if pos_slot < 4 {
                    rep0 = pos_slot as u32;
                } else {
                    let num_direct = (pos_slot >> 1) - 1;
                    let mut dist = ((2 | (pos_slot & 1)) as u32) << num_direct;
                    if pos_slot < 14 {
                        // In LZMA1, reverse tree sits at `pos_decoders[dist - pos_slot - 1 + m]`
                        // with m starting at 1; since dist - pos_slot >= 0 and m >= 1,
                        // index `(dist - pos_slot) + (m - 1)` starts at 0 for pos_slot = 4.
                        let base = (dist as usize) - pos_slot;
                        let mut m = 1usize;
                        let mut sym = 0usize;
                        for i in 0..num_direct {
                            let p = pos_decoders
                                .get_mut(base + m - 1)
                                .ok_or_else(|| "LZMA1 pos_decoders out of bounds".to_string())?;
                            let bit = rc.decode_bit(p)?;
                            m = (m << 1) | bit;
                            sym |= bit << i;
                        }
                        dist = dist.wrapping_add(sym as u32);
                    } else {
                        let direct = rc.decode_direct_bits(num_direct - 4)?;
                        dist = dist.wrapping_add(direct << 4);
                        let align = rc.decode_bit_tree_rev(&mut pos_align_dec, 0, 4)?;
                        dist = dist.wrapping_add(align as u32);
                        if dist == u32::MAX {
                            rc.normalize()?;
                            if rc.code != 0 || rc.pos != rc.data.len() {
                                return Err("trailing or corrupt data in Inno Setup LZMA1 header"
                                    .to_string());
                            }
                            break;
                        }
                    }
                    rep0 = dist;
                }
            }
            let dist = rep0 as usize;
            if dist >= out.len() || dist >= dict_size.max(4096) as usize {
                return Err("LZMA1 back-reference distance out of range".to_string());
            }
            if out.len().saturating_add(len) > max_out {
                return Err("Inno Setup LZMA1 header exceeds size limit".to_string());
            }
            for _ in 0..len {
                let b = out[out.len() - 1 - dist];
                out.push(b);
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Pure-Rust RFC 1950/1951 zlib/DEFLATE decoder (for zlib-compressed Setup0)
// ---------------------------------------------------------------------------

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_count: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, String> {
        while self.bit_count < n {
            let b = *self
                .data
                .get(self.pos)
                .ok_or_else(|| "truncated deflate stream".to_string())?;
            self.pos += 1;
            self.bit_buf |= u32::from(b) << self.bit_count;
            self.bit_count += 8;
        }
        let val = self.bit_buf & ((1u32 << n) - 1);
        self.bit_buf >>= n;
        self.bit_count -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop_bits = self.bit_count % 8;
        self.bit_buf >>= drop_bits;
        self.bit_count -= drop_bits;
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err("invalid Huffman code length".to_string());
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..16 {
            offsets[bits] = total;
            total = total.saturating_add(counts[bits]);
        }
        let mut symbols = vec![0u16; usize::from(total)];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = usize::from(offsets[usize::from(len)]);
                offsets[usize::from(len)] += 1;
                symbols[idx] = sym as u16;
            }
        }
        Ok(HuffTable { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: usize = 0;
        for len in 1..16 {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let sym_idx = index + (code - first) as usize;
                return self
                    .symbols
                    .get(sym_idx)
                    .copied()
                    .ok_or_else(|| "invalid Huffman symbol".to_string());
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid Huffman code".to_string())
    }
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Decompresses a zlib-wrapped DEFLATE stream with strict output cap and Adler-32 check.
pub fn decompress_zlib(payload: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 6 {
        return Err("truncated zlib stream".to_string());
    }
    let cmf = payload[0];
    let flg = payload[1];
    if (cmf & 0x0F) != 8 || (cmf >> 4) > 7 || ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib header".to_string());
    }
    if (flg & 0x20) != 0 {
        return Err("preset zlib dictionary not supported".to_string());
    }
    const LEN_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut br = BitReader::new(&payload[2..payload.len() - 4]);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_le()? as usize;
                let nlen = br.read_u16_le()?;
                if (len as u16) != !nlen {
                    return Err("corrupt stored deflate block".to_string());
                }
                if out.len().saturating_add(len) > max_out {
                    return Err("zlib header exceeds size limit".to_string());
                }
                for _ in 0..len {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_tbl, dist_tbl) = if btype == 1 {
                    let mut lit_lens = vec![0u8; 288];
                    for b in &mut lit_lens[0..144] {
                        *b = 8;
                    }
                    for b in &mut lit_lens[144..256] {
                        *b = 9;
                    }
                    for b in &mut lit_lens[256..280] {
                        *b = 7;
                    }
                    for b in &mut lit_lens[280..288] {
                        *b = 8;
                    }
                    let dist_lens = vec![5u8; 32];
                    (HuffTable::build(&lit_lens)?, HuffTable::build(&dist_lens)?)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    if hlit > 286 || hdist > 30 {
                        return Err("invalid dynamic deflate table sizes".to_string());
                    }
                    let mut cl_lens = [0u8; 19];
                    for &idx in &CL_ORDER[..hclen] {
                        cl_lens[idx] = br.read_bits(3)? as u8;
                    }
                    let cl_tbl = HuffTable::build(&cl_lens)?;
                    let total = hlit + hdist;
                    let mut lens = Vec::with_capacity(total);
                    while lens.len() < total {
                        let sym = cl_tbl.decode(&mut br)?;
                        match sym {
                            0..=15 => lens.push(sym as u8),
                            16 => {
                                let prev = *lens
                                    .last()
                                    .ok_or_else(|| "invalid deflate repeat".to_string())?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep {
                                    lens.push(prev);
                                }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                lens.resize(lens.len() + rep, 0);
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                lens.resize(lens.len() + rep, 0);
                            }
                            _ => return Err("invalid deflate code-length symbol".to_string()),
                        }
                        if lens.len() > total {
                            return Err("deflate code lengths overflow".to_string());
                        }
                    }
                    (
                        HuffTable::build(&lens[..hlit])?,
                        HuffTable::build(&lens[hlit..])?,
                    )
                };
                loop {
                    let sym = lit_tbl.decode(&mut br)?;
                    if sym < 256 {
                        if out.len() >= max_out {
                            return Err("zlib header exceeds size limit".to_string());
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let lidx = (sym as usize).checked_sub(257).unwrap_or(99);
                        if lidx >= LEN_BASE.len() {
                            return Err("invalid deflate length symbol".to_string());
                        }
                        let len = LEN_BASE[lidx] + br.read_bits(LEN_EXTRA[lidx])? as usize;
                        let dsym = dist_tbl.decode(&mut br)? as usize;
                        if dsym >= DIST_BASE.len() {
                            return Err("invalid deflate distance symbol".to_string());
                        }
                        let dist = DIST_BASE[dsym] + br.read_bits(DIST_EXTRA[dsym])? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("deflate distance out of range".to_string());
                        }
                        if out.len().saturating_add(len) > max_out {
                            return Err("zlib header exceeds size limit".to_string());
                        }
                        for _ in 0..len {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("invalid deflate block type".to_string()),
        }
        if bfinal != 0 {
            break;
        }
    }
    br.align_byte();
    let consumed = br.pos.saturating_sub(usize::from(br.bit_count / 8));
    if consumed != br.data.len() {
        return Err("trailing data in zlib deflate stream".to_string());
    }
    let want_adler = u32_be(payload, payload.len() - 4).unwrap_or(0);
    if adler32(&out) != want_adler {
        return Err("zlib Adler-32 checksum mismatch".to_string());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// PE32 / PE32+ and Inno Setup 6.3+ x64 validation
// ---------------------------------------------------------------------------

struct PeInfo {
    pe_end: usize,
    cert_off: usize,
    cert_size: usize,
}

fn parse_pe_container(
    label: &str,
    data: &[u8],
    allow_pe32: bool,
    allow_dll: bool,
) -> Result<PeInfo, String> {
    if data.len() < 0x40 || &data[0..2] != b"MZ" {
        return Err(format!("{label}: not a valid Windows PE executable"));
    }
    let pe_off = u32_le(data, 0x3C).unwrap_or(0) as usize;
    if pe_off < 0x40 || pe_off.saturating_add(24) > data.len() {
        return Err(format!("{label}: truncated Windows PE header"));
    }
    if &data[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err(format!("{label}: missing PE signature"));
    }
    let machine = u16_le(data, pe_off + 4).unwrap_or(0);
    let num_sections = u16_le(data, pe_off + 6).unwrap_or(0) as usize;
    let opt_size = u16_le(data, pe_off + 20).unwrap_or(0) as usize;
    let characteristics = u16_le(data, pe_off + 22).unwrap_or(0);
    if num_sections == 0 {
        return Err(format!("{label}: Windows PE executable has no sections"));
    }
    if (characteristics & 0x0002) == 0 {
        return Err(format!(
            "{label}: PE characteristics 0x{characteristics:x} missing EXECUTABLE_IMAGE"
        ));
    }
    if !allow_dll && (characteristics & 0x2000) != 0 {
        return Err(format!(
            "{label}: Windows PE is a DLL (0x2000), not an executable"
        ));
    }
    if opt_size < 2 || pe_off.saturating_add(24).saturating_add(opt_size) > data.len() {
        return Err(format!("{label}: truncated Windows PE optional header"));
    }
    let opt_magic = u16_le(data, pe_off + 24).unwrap_or(0);
    if machine == 0x8664 {
        if opt_magic != 0x020B {
            return Err(format!(
                "{label}: Windows PE optional magic 0x{opt_magic:x} is not PE32+ (0x020b)"
            ));
        }
    } else if allow_pe32 && machine == 0x014C {
        if opt_magic != 0x010B {
            return Err(format!(
                "{label}: Windows PE32 optional magic 0x{opt_magic:x} is not PE32 (0x010b)"
            ));
        }
    } else {
        return Err(format!(
            "{label}: Windows PE machine 0x{machine:x} does not match x64 (0x8664)"
        ));
    }
    let sec_start = pe_off.saturating_add(24).saturating_add(opt_size);
    let sec_table_end = sec_start.saturating_add(num_sections.saturating_mul(40));
    if sec_table_end > data.len() {
        return Err(format!("{label}: truncated Windows PE section table"));
    }
    let mut pe_end = sec_table_end;
    for i in 0..num_sections {
        let off = sec_start + i * 40;
        let raw_size = u32_le(data, off + 16).unwrap_or(0) as usize;
        let raw_ptr = u32_le(data, off + 20).unwrap_or(0) as usize;
        if raw_ptr > 0 {
            let end = raw_ptr
                .checked_add(raw_size)
                .ok_or_else(|| format!("{label}: overflow in PE section {i}"))?;
            if end > data.len() {
                return Err(format!("{label}: truncated Windows PE section {i}"));
            }
            pe_end = pe_end.max(end);
        }
    }
    let dd_count_rel = if opt_magic == 0x020B { 108 } else { 92 };
    let dd_sec_rel = if opt_magic == 0x020B { 144 } else { 128 };
    let mut cert_off = 0usize;
    let mut cert_size = 0usize;
    if opt_size >= dd_sec_rel + 8 {
        let num_rva = u32_le(data, pe_off + 24 + dd_count_rel).unwrap_or(0);
        if num_rva > 4 {
            cert_off = u32_le(data, pe_off + 24 + dd_sec_rel).unwrap_or(0) as usize;
            cert_size = u32_le(data, pe_off + 24 + dd_sec_rel + 4).unwrap_or(0) as usize;
        }
    }
    if (cert_off == 0) != (cert_size == 0) {
        return Err(format!(
            "{label}: malformed PE Authenticode security directory"
        ));
    }
    if cert_size > 0 && (cert_off < pe_end || cert_off.checked_add(cert_size) != Some(data.len())) {
        return Err(format!(
            "{label}: PE Authenticode table does not match file bounds"
        ));
    }
    Ok(PeInfo {
        pe_end,
        cert_off,
        cert_size,
    })
}

fn is_inno_arch_ident(tok: &str) -> bool {
    matches!(
        tok,
        "x86"
            | "x86compatible"
            | "x86os"
            | "x64"
            | "x64compatible"
            | "x64os"
            | "arm64"
            | "arm32compatible"
            | "win64"
            | "ia64"
            | "compatible"
    )
}

#[derive(Clone, Copy)]
enum ArchEnv {
    X64,
    X86,
    Ia64,
    Arm64,
}

fn eval_arch_ident(tok: &str, env: ArchEnv) -> Option<bool> {
    if !is_inno_arch_ident(tok) {
        return None;
    }
    Some(match env {
        ArchEnv::X64 => matches!(
            tok,
            "x64" | "x64os" | "x64compatible" | "win64" | "x86compatible" | "compatible"
        ),
        ArchEnv::X86 => matches!(tok, "x86" | "x86os" | "x86compatible" | "compatible"),
        ArchEnv::Ia64 => matches!(tok, "ia64" | "win64" | "compatible"),
        ArchEnv::Arm64 => matches!(tok, "arm64" | "arm32compatible" | "win64" | "compatible"),
    })
}

fn tokenize_inno_arch(expr: &str) -> Option<Vec<String>> {
    if expr.len() > INNO_ARCH_MAX_LEN {
        return None;
    }
    let bytes = expr.as_bytes();
    let mut raw = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'(' || b == b')' {
            raw.push((b as char).to_string());
            i += 1;
        } else if b.is_ascii_alphanumeric() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            raw.push(expr[start..i].to_ascii_lowercase());
        } else {
            return None;
        }
    }
    if raw.is_empty() {
        return None;
    }
    let mut out: Vec<String> = Vec::with_capacity(raw.len().min(INNO_ARCH_MAX_TOKENS));
    for tok in raw {
        if let Some(prev) = out.last() {
            let prev_val = prev == ")" || is_inno_arch_ident(prev);
            let cur_val = tok == "(" || tok == "not" || is_inno_arch_ident(&tok);
            if prev_val && cur_val {
                out.push("or".to_string());
            }
        }
        out.push(tok);
        if out.len() > INNO_ARCH_MAX_TOKENS {
            return None;
        }
    }
    Some(out)
}

fn eval_inno_arch_expr(expr: &str, env: ArchEnv) -> Option<bool> {
    let tokens = tokenize_inno_arch(expr)?;
    let mut pos = 0usize;

    fn parse_or(tokens: &[String], pos: &mut usize, env: ArchEnv, depth: usize) -> Option<bool> {
        if depth > INNO_ARCH_MAX_DEPTH {
            return None;
        }
        let mut left = parse_and(tokens, pos, env, depth)?;
        while tokens.get(*pos).map(String::as_str) == Some("or") {
            *pos += 1;
            let right = parse_and(tokens, pos, env, depth)?;
            left = left || right;
        }
        Some(left)
    }

    fn parse_and(tokens: &[String], pos: &mut usize, env: ArchEnv, depth: usize) -> Option<bool> {
        let mut left = parse_not(tokens, pos, env, depth)?;
        while tokens.get(*pos).map(String::as_str) == Some("and") {
            *pos += 1;
            let right = parse_not(tokens, pos, env, depth)?;
            left = left && right;
        }
        Some(left)
    }

    fn parse_not(tokens: &[String], pos: &mut usize, env: ArchEnv, depth: usize) -> Option<bool> {
        let mut neg = false;
        while tokens.get(*pos).map(String::as_str) == Some("not") {
            *pos += 1;
            neg = !neg;
        }
        let val = parse_atom(tokens, pos, env, depth)?;
        Some(if neg { !val } else { val })
    }

    fn parse_atom(tokens: &[String], pos: &mut usize, env: ArchEnv, depth: usize) -> Option<bool> {
        let tok = tokens.get(*pos)?;
        if tok == "(" {
            *pos += 1;
            let val = parse_or(tokens, pos, env, depth + 1)?;
            if tokens.get(*pos).map(String::as_str) != Some(")") {
                return None;
            }
            *pos += 1;
            return Some(val);
        }
        let val = eval_arch_ident(tok, env)?;
        *pos += 1;
        Some(val)
    }

    let val = parse_or(&tokens, &mut pos, env, 0)?;
    (pos == tokens.len()).then_some(val)
}

fn inno_arch_is_x64_only(expr: &str) -> bool {
    eval_inno_arch_expr(expr, ArchEnv::X64) == Some(true)
        && eval_inno_arch_expr(expr, ArchEnv::X86) == Some(false)
        && eval_inno_arch_expr(expr, ArchEnv::Ia64) == Some(false)
        && eval_inno_arch_expr(expr, ArchEnv::Arm64) == Some(false)
}

struct InnoOffsetTable {
    version: u32,
    total_size: usize,
    offset_exe: usize,
    uncompressed_exe: u32,
    offset0: usize,
    offset1: usize,
}

fn find_inno_offset_table(data: &[u8], pe_end: usize) -> Option<InnoOffsetTable> {
    let hay = data.get(..pe_end)?;
    let mut start = 0usize;
    while start + INNO_OFFSET_TABLE_ID.len() <= hay.len() {
        let rel = hay[start..]
            .windows(INNO_OFFSET_TABLE_ID.len())
            .position(|w| w == INNO_OFFSET_TABLE_ID)?;
        let hit = start + rel;
        start = hit + 1;
        // Inno 6.4+ 64-byte table (Version == 2 with Flags).
        if hit + 64 <= pe_end && u32_le(hay, hit + 12) == Some(2) {
            let stored = u32_le(hay, hit + 60)?;
            if crc32(&hay[hit..hit + 60]) == stored {
                return Some(InnoOffsetTable {
                    version: 2,
                    total_size: usize::try_from(u64_le(hay, hit + 16)?).ok()?,
                    offset_exe: usize::try_from(u64_le(hay, hit + 24)?).ok()?,
                    uncompressed_exe: u32_le(hay, hit + 32)?,
                    offset0: usize::try_from(u64_le(hay, hit + 40)?).ok()?,
                    offset1: usize::try_from(u64_le(hay, hit + 48)?).ok()?,
                });
            }
        }
        // Inno 6.4 60-byte variant without trailing Flags (Version == 2).
        if hit + 60 <= pe_end && u32_le(hay, hit + 12) == Some(2) {
            let stored = u32_le(hay, hit + 56)?;
            if crc32(&hay[hit..hit + 56]) == stored {
                return Some(InnoOffsetTable {
                    version: 2,
                    total_size: usize::try_from(u64_le(hay, hit + 16)?).ok()?,
                    offset_exe: usize::try_from(u64_le(hay, hit + 24)?).ok()?,
                    uncompressed_exe: u32_le(hay, hit + 32)?,
                    offset0: usize::try_from(u64_le(hay, hit + 40)?).ok()?,
                    offset1: usize::try_from(u64_le(hay, hit + 48)?).ok()?,
                });
            }
        }
        // Inno 6.0-6.3 44-byte table (Version == 1, 32-bit offsets).
        if hit + 44 <= pe_end && u32_le(hay, hit + 12) == Some(1) {
            let stored = u32_le(hay, hit + 40)?;
            if crc32(&hay[hit..hit + 40]) == stored {
                return Some(InnoOffsetTable {
                    version: 1,
                    total_size: u32_le(hay, hit + 16)? as usize,
                    offset_exe: u32_le(hay, hit + 20)? as usize,
                    uncompressed_exe: u32_le(hay, hit + 24)?,
                    offset0: u32_le(hay, hit + 32)? as usize,
                    offset1: u32_le(hay, hit + 36)? as usize,
                });
            }
        }
    }
    None
}

fn read_inno_block(
    data: &[u8],
    pos: usize,
    limit: usize,
    wide_size: bool,
    decompress: bool,
) -> Result<(Vec<u8>, usize), String> {
    let hdr_len = if wide_size { 13 } else { 9 };
    if pos.saturating_add(hdr_len) > limit {
        return Err("truncated Inno Setup block header".to_string());
    }
    let hdr_crc = u32_le(data, pos).ok_or("truncated block CRC")?;
    let hdr_body = &data[pos + 4..pos + hdr_len];
    if crc32(hdr_body) != hdr_crc {
        return Err("Inno Setup block header CRC mismatch".to_string());
    }
    let (stored_sz, comp) = if wide_size {
        (
            usize::try_from(u64_le(data, pos + 4).unwrap_or(0))
                .map_err(|_| "Inno Setup block size overflow")?,
            data[pos + 12],
        )
    } else {
        (u32_le(data, pos + 4).unwrap_or(0) as usize, data[pos + 8])
    };
    if comp > 1 {
        return Err(format!("unknown Inno Setup block compression flag {comp}"));
    }
    let mut p_cur = pos + hdr_len;
    if stored_sz == 0 || p_cur.saturating_add(stored_sz) > limit {
        return Err("truncated Inno Setup compressed block".to_string());
    }
    let mut rem = stored_sz;
    let mut payload = if decompress {
        Vec::with_capacity(stored_sz.min(65536))
    } else {
        Vec::new()
    };
    while rem > 0 {
        if rem < 5 {
            return Err("malformed Inno Setup sub-block framing".to_string());
        }
        let sub_crc = u32_le(data, p_cur).ok_or("truncated sub-block CRC")?;
        p_cur += 4;
        let take = (rem - 4).min(4096);
        let chunk = &data[p_cur..p_cur + take];
        if crc32(chunk) != sub_crc {
            return Err("Inno Setup block sub-chunk CRC mismatch".to_string());
        }
        if decompress {
            payload.extend_from_slice(chunk);
        }
        p_cur += take;
        rem -= 4 + take;
    }
    if !decompress {
        return Ok((Vec::new(), p_cur));
    }
    if comp == 0 {
        if payload.len() > INNO_MAX_BLOCK0_OUT {
            return Err("Inno Setup Setup0 header exceeds size limit".to_string());
        }
        return Ok((payload, p_cur));
    }
    if payload.len() >= 6
        && (payload[0] & 0x0F) == 8
        && (payload[0] >> 4) <= 7
        && (payload[1] & 0x20) == 0
        && ((u16::from(payload[0]) << 8) | u16::from(payload[1])) % 31 == 0
    {
        let out = decompress_zlib(&payload, INNO_MAX_BLOCK0_OUT)?;
        return Ok((out, p_cur));
    }
    let out = decompress_lzma1(&payload, INNO_MAX_BLOCK0_OUT)?;
    Ok((out, p_cur))
}

fn parse_inno_banner_version(banner: &[u8]) -> Option<(u32, u32, u32)> {
    fn take_digits(slice: &[u8]) -> Option<(u32, &[u8])> {
        let len = slice.iter().take_while(|b| b.is_ascii_digit()).count();
        if len == 0 {
            return None;
        }
        let val = std::str::from_utf8(&slice[..len]).ok()?.parse().ok()?;
        Some((val, &slice[len..]))
    }
    let rest = banner.strip_prefix(b"Inno Setup Setup Data (")?;
    let (maj, after_maj) = take_digits(rest)?;
    let after_dot1 = after_maj.strip_prefix(b".")?;
    let (min, after_min) = take_digits(after_dot1)?;
    let pat = after_min
        .strip_prefix(b".")
        .and_then(take_digits)
        .map_or(0, |(v, _)| v);
    Some((maj, min, pat))
}

fn decode_utf16_le_bytes(raw: &[u8]) -> Option<String> {
    if !raw.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    String::from_utf16(&units).ok()
}

/// Returns true when decompressed Inno Setup `Block0` contains an exact
/// length-prefixed UTF-16LE string entry matching `text`.
pub fn inno_block0_has_utf16_str(block0: &[u8], text: &str) -> bool {
    let mut enc = Vec::with_capacity(4 + text.len() * 2);
    let units: Vec<u16> = text.encode_utf16().collect();
    let byte_len = (units.len() * 2) as u32;
    enc.extend_from_slice(&byte_len.to_le_bytes());
    for u in units {
        enc.extend_from_slice(&u.to_le_bytes());
    }
    block0.windows(enc.len()).any(|w| w == enc.as_slice())
}

/// Validates an Inno Setup 6.3+ x64 installer wrapper and extracts verified `Setup0` metadata.
pub fn inspect_inno_setup_x64(label: &str, data: &[u8]) -> Result<InnoMeta, String> {
    let pe = parse_pe_container(label, data, true, false)?;
    let payload_limit = if pe.cert_size > 0 {
        pe.cert_off
    } else {
        data.len()
    };
    if payload_limit <= pe.pe_end {
        return Err(format!(
            "{label}: Windows PE has no Inno Setup payload overlay (not an Inno Setup x64 installer)"
        ));
    }
    let table = find_inno_offset_table(data, pe.pe_end).ok_or_else(|| {
        format!(
            "{label}: missing CRC-verified Inno Setup offset table in PE image (arbitrary PE32 rejected)"
        )
    })?;
    let total_sz = table.total_size;
    if pe.cert_size > 0 {
        if total_sz > pe.cert_off || pe.cert_off - total_sz >= 8 {
            return Err(format!(
                "{label}: Inno Setup TotalSize ({total_sz}) conflicts with Authenticode table at {}",
                pe.cert_off
            ));
        }
        if data[total_sz..pe.cert_off].iter().any(|&b| b != 0) {
            return Err(format!(
                "{label}: non-zero padding before PE Authenticode table"
            ));
        }
    } else if total_sz != data.len() {
        return Err(format!(
            "{label}: Inno Setup TotalSize ({total_sz}) does not match file size ({}); truncated or tampered",
            data.len()
        ));
    }
    if table.uncompressed_exe == 0 {
        return Err(format!("{label}: Inno Setup SetupEXE size is zero"));
    }
    let off0 = table.offset0;
    let off1 = table.offset1;
    let off_exe = table.offset_exe;
    if off0 < pe.pe_end
        || off1 < pe.pe_end
        || off_exe < pe.pe_end
        || off0 >= total_sz
        || off1 >= total_sz
        || off_exe >= total_sz
        || off0 == off1
        || off0 == off_exe
        || off1 == off_exe
    {
        return Err(format!("{label}: invalid Inno Setup section offsets"));
    }
    let s1_head = data.get(off1..off1.saturating_add(8)).unwrap_or(&[]);
    if !s1_head.starts_with(b"zlb\x1a") && !s1_head.starts_with(b"idska32\x1a") {
        return Err(format!("{label}: missing Inno Setup Setup1 data signature"));
    }
    if off0.saturating_add(64) > total_sz {
        return Err(format!("{label}: truncated Inno Setup Setup0 banner"));
    }
    let (maj, min, pat) = parse_inno_banner_version(&data[off0..off0 + 64])
        .ok_or_else(|| format!("{label}: missing Inno Setup Setup Data version banner"))?;
    if maj != 6 || min < 3 {
        return Err(format!(
            "{label}: Inno Setup {maj}.{min}.{pat} unsupported (requires Inno Setup 6.3+ for x64 metadata)"
        ));
    }

    let wide_size = table.version >= 2;
    let mut blk_pos = off0 + 64;
    if wide_size && blk_pos.saturating_add(53) <= total_sz {
        let enc_crc = u32_le(data, blk_pos).unwrap_or(0);
        if crc32(&data[blk_pos + 4..blk_pos + 53]) == enc_crc {
            if data[blk_pos + 4] != 0 {
                return Err(format!(
                    "{label}: encrypted Inno Setup headers are not allowed in public installers"
                ));
            }
            blk_pos += 53;
        }
    }
    let (block0, next_pos) = read_inno_block(data, blk_pos, total_sz, wide_size, true)
        .map_err(|e| format!("{label}: {e}"))?;
    let (_, _) = read_inno_block(data, next_pos, total_sz, wide_size, false)
        .map_err(|e| format!("{label}: Block1: {e}"))?;
    let (_, exe_end) = read_inno_block(data, off_exe, total_sz, wide_size, false)
        .map_err(|e| format!("{label}: SetupEXE: {e}"))?;
    if exe_end > total_sz {
        return Err(format!("{label}: truncated Inno Setup SetupEXE payload"));
    }

    let mut hdr_strings = Vec::with_capacity(32);
    let mut cur = 0usize;
    for _ in 0..32 {
        if cur.saturating_add(4) > block0.len() {
            return Err(format!(
                "{label}: truncated Inno Setup TSetupHeader string table"
            ));
        }
        let slen_i = i32::from_le_bytes(block0[cur..cur + 4].try_into().unwrap());
        if !(0..=65536).contains(&slen_i) || slen_i % 2 != 0 {
            return Err(format!(
                "{label}: malformed Inno Setup TSetupHeader string entry"
            ));
        }
        let slen = slen_i as usize;
        if cur.saturating_add(4).saturating_add(slen) > block0.len() {
            return Err(format!(
                "{label}: truncated Inno Setup TSetupHeader string value"
            ));
        }
        let s = decode_utf16_le_bytes(&block0[cur + 4..cur + 4 + slen])
            .ok_or_else(|| format!("{label}: invalid UTF-16LE in Inno Setup TSetupHeader"))?;
        hdr_strings.push(s);
        cur += 4 + slen;
    }

    let arch_allowed = hdr_strings[30].trim().to_string();
    let arch_64 = hdr_strings[31].trim().to_string();
    if !inno_arch_is_x64_only(&arch_allowed) {
        return Err(format!(
            "{label}: Inno Setup ArchitecturesAllowed={arch_allowed:?} does not target x64 exclusively"
        ));
    }
    if !inno_arch_is_x64_only(&arch_64) {
        return Err(format!(
            "{label}: Inno Setup ArchitecturesInstallIn64BitMode={arch_64:?} does not enforce 64-bit install mode"
        ));
    }

    Ok(InnoMeta {
        inno_version: format!("{maj}.{min}.{pat}"),
        app_name: hdr_strings[0].clone(),
        app_version: hdr_strings[9].clone(),
        architectures_allowed: arch_allowed,
        architectures_64bit: arch_64,
        block0,
        signed: pe.cert_size > 0,
    })
}

// ---------------------------------------------------------------------------
// Universal Mach-O validation and code-signature-invariant SHA-256
// ---------------------------------------------------------------------------

/// Validates a universal Mach-O (`x86_64` + `arm64`) executable and computes its
/// code-signature-invariant SHA-256 digest (byte-identical to `release.py`).
pub fn macho_code_sha256(label: &str, data: &[u8]) -> Result<String, String> {
    if data.len() < 8 {
        return Err(format!(
            "{label}: truncated Mach-O binary ({} bytes)",
            data.len()
        ));
    }
    let big_endian = match &data[0..4] {
        b"\xca\xfe\xba\xbe" => true,
        b"\xbe\xba\xfe\xca" => false,
        _ => {
            return Err(format!(
                "{label}: expected universal Mach-O fat binary (0xcafebabe)"
            ));
        }
    };
    let read_fat_u32 = |off: usize| -> Option<u32> {
        if big_endian {
            u32_be(data, off)
        } else {
            u32_le(data, off)
        }
    };
    let nfat = read_fat_u32(4).unwrap_or(0) as usize;
    if !(2..=16).contains(&nfat) {
        return Err(format!(
            "{label}: universal Mach-O must contain 2..16 slices, got {nfat}"
        ));
    }
    let header_end = 8usize.saturating_add(nfat.saturating_mul(20));
    if header_end > data.len() {
        return Err(format!("{label}: truncated universal Mach-O fat header"));
    }

    let mut slices: Vec<(u32, u32, usize, usize)> = Vec::with_capacity(nfat);
    let mut seen_x64 = false;
    let mut seen_arm = false;
    for i in 0..nfat {
        let base = 8 + i * 20;
        let cputype = read_fat_u32(base).unwrap_or(0);
        let cpusub = read_fat_u32(base + 4).unwrap_or(0);
        let off = read_fat_u32(base + 8).unwrap_or(0) as usize;
        let sz = read_fat_u32(base + 12).unwrap_or(0) as usize;
        if slices.iter().any(|s| s.0 == cputype) {
            return Err(format!("{label}: duplicate Mach-O CPU slice 0x{cputype:x}"));
        }
        if off < header_end || sz < 32 || off.checked_add(sz).is_none_or(|e| e > data.len()) {
            return Err(format!("{label}: truncated or invalid Mach-O slice {i}"));
        }
        if cputype == MACHO_CPU_X86_64 {
            seen_x64 = true;
        }
        if cputype == MACHO_CPU_ARM64 {
            seen_arm = true;
        }
        slices.push((cputype, cpusub, off, sz));
    }
    if !seen_x64 || !seen_arm {
        return Err(format!(
            "{label}: universal Mach-O must include both x86_64 and arm64 slices"
        ));
    }

    let mut by_off = slices.clone();
    by_off.sort_by_key(|s| s.2);
    let mut prev_end = header_end;
    for &(_, _, off, sz) in &by_off {
        if off < prev_end {
            return Err(format!("{label}: overlapping Mach-O fat slices"));
        }
        if data[prev_end..off].iter().any(|&b| b != 0) {
            return Err(format!(
                "{label}: non-zero padding between Mach-O fat slices"
            ));
        }
        prev_end = off + sz;
    }
    if prev_end != data.len() {
        return Err(format!(
            "{label}: unexpected trailing bytes after last Mach-O fat slice"
        ));
    }

    slices.sort_by_key(|s| (s.0, s.1));
    let mut hasher = Sha256::new();
    hasher.update(b"zenith-macho-code-v1\0");
    hasher.update(&(nfat as u32).to_le_bytes());

    for (cputype, cpusub, off, sz) in slices {
        let sl = &data[off..off + sz];
        let magic = u32_le(sl, 0).unwrap_or(0);
        let hdr_cpu = u32_le(sl, 4).unwrap_or(0);
        let hdr_sub = u32_le(sl, 8).unwrap_or(0);
        let ftype = u32_le(sl, 12).unwrap_or(0);
        let ncmds = u32_le(sl, 16).unwrap_or(0) as usize;
        let sizeofcmds = u32_le(sl, 20).unwrap_or(0) as usize;
        let flags = u32_le(sl, 24).unwrap_or(0);
        if magic != MACHO_MH_MAGIC_64 {
            return Err(format!(
                "{label}: Mach-O slice 0x{cputype:x} is not 64-bit little-endian Mach-O"
            ));
        }
        if hdr_cpu != cputype || hdr_sub != cpusub {
            return Err(format!("{label}: Mach-O slice header CPU mismatch"));
        }
        if ftype != MACHO_MH_EXECUTE {
            return Err(format!(
                "{label}: Mach-O slice 0x{cputype:x} filetype {ftype} is not MH_EXECUTE"
            ));
        }
        let cmds_end = 32usize.saturating_add(sizeofcmds);
        if ncmds == 0 || sizeofcmds == 0 || cmds_end > sl.len() || ncmds > sizeofcmds / 8 {
            return Err(format!(
                "{label}: truncated or invalid Mach-O load commands"
            ));
        }

        let mut pos = 32usize;
        let mut parsed_cmds: Vec<(u32, &[u8])> = Vec::with_capacity(ncmds.min(256));
        let mut text_seg: Option<(usize, usize, Option<usize>)> = None;
        let mut linkedit_seg: Option<(usize, usize)> = None;
        let mut other_segs: Vec<([u8; 16], usize, usize)> = Vec::new();
        let mut file_segs: Vec<(usize, usize)> = Vec::new();
        let mut code_sig: Option<(usize, usize)> = None;
        let mut pre_sig_le_end = 0usize;

        for _ in 0..ncmds {
            if pos + 8 > cmds_end {
                return Err(format!("{label}: truncated Mach-O load command header"));
            }
            let cmd = u32_le(sl, pos).unwrap_or(0);
            let cmdsize = u32_le(sl, pos + 4).unwrap_or(0) as usize;
            if cmdsize < 8 || !cmdsize.is_multiple_of(8) || pos + cmdsize > cmds_end {
                return Err(format!(
                    "{label}: invalid Mach-O load command size {cmdsize}"
                ));
            }
            let raw_cmd = &sl[pos..pos + cmdsize];
            pos += cmdsize;
            parsed_cmds.push((cmd, raw_cmd));

            if cmd == MACHO_LC_SEGMENT_64 {
                if cmdsize < 72 {
                    return Err(format!("{label}: truncated LC_SEGMENT_64"));
                }
                let segname_raw: [u8; 16] = raw_cmd[8..24].try_into().unwrap();
                let segname_end = segname_raw.iter().position(|&b| b == 0).unwrap_or(16);
                let segname = &segname_raw[..segname_end];
                let fileoff = usize::try_from(u64_le(raw_cmd, 40).unwrap_or(0))
                    .map_err(|_| format!("{label}: segment fileoff overflow"))?;
                let filesize = usize::try_from(u64_le(raw_cmd, 48).unwrap_or(0))
                    .map_err(|_| format!("{label}: segment filesize overflow"))?;
                let nsects = u32_le(raw_cmd, 64).unwrap_or(0) as usize;
                if fileoff.checked_add(filesize).is_none_or(|e| e > sl.len()) {
                    return Err(format!("{label}: truncated Mach-O segment"));
                }
                if cmdsize < 72usize.saturating_add(nsects.saturating_mul(80)) {
                    return Err(format!("{label}: truncated Mach-O segment sections"));
                }
                if filesize > 0 {
                    file_segs.push((fileoff, filesize));
                }
                if segname == b"__TEXT" {
                    if text_seg.is_some() {
                        return Err(format!("{label}: duplicate Mach-O __TEXT segment"));
                    }
                    let mut first_sect: Option<usize> = None;
                    let mut sp = 72usize;
                    for _ in 0..nsects {
                        let s_size = usize::try_from(u64_le(raw_cmd, sp + 40).unwrap_or(0))
                            .map_err(|_| format!("{label}: __TEXT section size overflow"))?;
                        let s_off = u32_le(raw_cmd, sp + 48).unwrap_or(0) as usize;
                        let s_flags = u32_le(raw_cmd, sp + 64).unwrap_or(0);
                        let sect_type = s_flags & 0xFF;
                        if s_off > 0 && s_size > 0 && !matches!(sect_type, 1 | 12) {
                            if s_off
                                .checked_add(s_size)
                                .is_none_or(|e| e > fileoff + filesize)
                            {
                                return Err(format!("{label}: truncated __TEXT section"));
                            }
                            first_sect = Some(first_sect.map_or(s_off, |cur| cur.min(s_off)));
                        }
                        sp += 80;
                    }
                    text_seg = Some((fileoff, filesize, first_sect));
                } else if segname == b"__LINKEDIT" {
                    if linkedit_seg.is_some() {
                        return Err(format!("{label}: duplicate Mach-O __LINKEDIT segment"));
                    }
                    if cmdsize != 72 || nsects != 0 {
                        return Err(format!(
                            "{label}: Mach-O __LINKEDIT must have cmdsize=72 and nsects=0"
                        ));
                    }
                    linkedit_seg = Some((fileoff, filesize));
                } else {
                    other_segs.push((segname_raw, fileoff, filesize));
                }
            } else if cmd == MACHO_LC_CODE_SIGNATURE {
                if cmdsize != 16 || code_sig.is_some() {
                    return Err(format!("{label}: invalid or duplicate LC_CODE_SIGNATURE"));
                }
                let doff = u32_le(raw_cmd, 8).unwrap_or(0) as usize;
                let dsz = u32_le(raw_cmd, 12).unwrap_or(0) as usize;
                code_sig = Some((doff, dsz));
            } else if cmd == MACHO_LC_SYMTAB && cmdsize >= 24 {
                let symoff = u32_le(raw_cmd, 8).unwrap_or(0) as usize;
                let nsyms = u32_le(raw_cmd, 12).unwrap_or(0) as usize;
                let stroff = u32_le(raw_cmd, 16).unwrap_or(0) as usize;
                let strsize = u32_le(raw_cmd, 20).unwrap_or(0) as usize;
                if nsyms > 0 {
                    pre_sig_le_end =
                        pre_sig_le_end.max(symoff.saturating_add(nsyms.saturating_mul(16)));
                }
                if strsize > 0 {
                    pre_sig_le_end = pre_sig_le_end.max(stroff.saturating_add(strsize));
                }
            } else if cmd == MACHO_LC_DYSYMTAB && cmdsize >= 80 {
                let pairs = [
                    (32, 36, 8usize),
                    (40, 44, 56),
                    (48, 52, 4),
                    (56, 60, 4),
                    (64, 68, 8),
                    (72, 76, 8),
                ];
                for (o_off, c_off, elem_sz) in pairs {
                    let tab_off = u32_le(raw_cmd, o_off).unwrap_or(0) as usize;
                    let tab_cnt = u32_le(raw_cmd, c_off).unwrap_or(0) as usize;
                    if tab_cnt > 0 {
                        pre_sig_le_end = pre_sig_le_end
                            .max(tab_off.saturating_add(tab_cnt.saturating_mul(elem_sz)));
                    }
                }
            } else if matches!(cmd, MACHO_LC_DYLD_INFO | MACHO_LC_DYLD_INFO_ONLY) && cmdsize >= 48 {
                for k in 0..5 {
                    let o = u32_le(raw_cmd, 8 + k * 8).unwrap_or(0) as usize;
                    let s = u32_le(raw_cmd, 12 + k * 8).unwrap_or(0) as usize;
                    if s > 0 {
                        pre_sig_le_end = pre_sig_le_end.max(o.saturating_add(s));
                    }
                }
            } else if matches!(
                cmd,
                MACHO_LC_FUNCTION_STARTS
                    | MACHO_LC_DATA_IN_CODE
                    | MACHO_LC_DYLIB_CODE_SIGN_DRS
                    | MACHO_LC_DYLD_EXPORTS_TRIE
                    | MACHO_LC_DYLD_CHAINED_FIXUPS
            ) && cmdsize >= 16
            {
                let doff = u32_le(raw_cmd, 8).unwrap_or(0) as usize;
                let dsz = u32_le(raw_cmd, 12).unwrap_or(0) as usize;
                if dsz > 0 {
                    pre_sig_le_end = pre_sig_le_end.max(doff.saturating_add(dsz));
                }
            }
        }

        if pos != cmds_end {
            return Err(format!(
                "{label}: Mach-O load commands did not fill sizeofcmds"
            ));
        }
        let Some((t_off, t_sz, Some(first_sect_off))) = text_seg else {
            return Err(format!(
                "{label}: Mach-O slice missing valid __TEXT segment"
            ));
        };
        if t_off != 0 || first_sect_off < cmds_end || first_sect_off > t_sz {
            return Err(format!("{label}: invalid Mach-O __TEXT layout"));
        }
        if sl[cmds_end..first_sect_off].iter().any(|&b| b != 0) {
            return Err(format!("{label}: non-zero bytes in Mach-O header padding"));
        }

        // Verify file-backed segments are non-overlapping, zero-padded in gaps, and cover the slice.
        file_segs.sort_by_key(|s| s.0);
        let mut seg_cursor = 0usize;
        for (s_off, s_sz) in file_segs {
            if s_off < seg_cursor {
                return Err(format!("{label}: overlapping Mach-O file-backed segments"));
            }
            if sl[seg_cursor..s_off].iter().any(|&b| b != 0) {
                return Err(format!(
                    "{label}: non-zero unmapped bytes between Mach-O segments"
                ));
            }
            seg_cursor = s_off + s_sz;
        }
        if seg_cursor != sl.len() {
            return Err(format!(
                "{label}: unmapped trailing bytes after last Mach-O segment"
            ));
        }

        if let Some((cs_off, cs_sz)) = code_sig {
            if cs_sz == 0 || cs_off.checked_add(cs_sz) != Some(sl.len()) {
                return Err(format!(
                    "{label}: Mach-O LC_CODE_SIGNATURE does not terminate slice cleanly"
                ));
            }
            let Some((le_off, le_sz)) = linkedit_seg else {
                return Err(format!(
                    "{label}: Mach-O LC_CODE_SIGNATURE requires __LINKEDIT segment"
                ));
            };
            if cs_off < le_off || cs_off + cs_sz > le_off + le_sz {
                return Err(format!("{label}: LC_CODE_SIGNATURE outside __LINKEDIT"));
            }
            let le_tail_base = le_off.max(pre_sig_le_end);
            if le_tail_base > cs_off || cs_off - le_tail_base > 16 {
                return Err(format!("{label}: unexpected gap before LC_CODE_SIGNATURE"));
            }
            if sl[le_tail_base..cs_off].iter().any(|&b| b != 0) {
                return Err(format!(
                    "{label}: non-zero padding before LC_CODE_SIGNATURE"
                ));
            }
        } else if let Some((le_off, le_sz)) = linkedit_seg {
            let le_end = le_off + le_sz;
            let le_tail_base = le_off.max(pre_sig_le_end);
            if le_tail_base > le_end || le_end - le_tail_base > 16 {
                return Err(format!(
                    "{label}: unexpected trailing data in unsigned __LINKEDIT"
                ));
            }
            if sl[le_tail_base..le_end].iter().any(|&b| b != 0) {
                return Err(format!("{label}: non-zero padding at end of __LINKEDIT"));
            }
        }

        hasher.update(b"slice\0");
        hasher.update(&cputype.to_le_bytes());
        hasher.update(&cpusub.to_le_bytes());
        hasher.update(&ftype.to_le_bytes());
        hasher.update(&flags.to_le_bytes());
        for (cmd, raw_cmd) in parsed_cmds {
            if cmd == MACHO_LC_CODE_SIGNATURE {
                continue;
            }
            let is_linkedit = cmd == MACHO_LC_SEGMENT_64 && {
                let name = &raw_cmd[8..24];
                let end = name.iter().position(|&b| b == 0).unwrap_or(16);
                &name[..end] == b"__LINKEDIT"
            };
            if is_linkedit {
                hasher.update(b"linkedit-cmd\0");
                hasher.update(&raw_cmd[0..32]);
                hasher.update(&raw_cmd[40..48]);
                hasher.update(&raw_cmd[56..72]);
            } else {
                hasher.update(b"cmd\0");
                hasher.update(&(raw_cmd.len() as u32).to_le_bytes());
                hasher.update(raw_cmd);
            }
        }
        hasher.update(b"text\0");
        hasher.update(&(first_sect_off as u64).to_le_bytes());
        hasher.update(&((t_sz - first_sect_off) as u64).to_le_bytes());
        hasher.update(&sl[first_sect_off..t_sz]);
        for (segname_raw, s_off, s_sz) in other_segs {
            if s_sz > 0 {
                hasher.update(b"seg\0");
                hasher.update(&segname_raw);
                hasher.update(&(s_sz as u64).to_le_bytes());
                hasher.update(&sl[s_off..s_off + s_sz]);
            }
        }
        if let Some((le_off, _)) = linkedit_seg {
            let le_payload_end = le_off.max(pre_sig_le_end);
            hasher.update(b"linkedit\0");
            hasher.update(&((le_payload_end - le_off) as u64).to_le_bytes());
            hasher.update(&sl[le_off..le_payload_end]);
        }
    }

    Ok(crypto::hex(&hasher.finalize()))
}

// ---------------------------------------------------------------------------
// Unified container / executable format validation
// ---------------------------------------------------------------------------

/// Validates executable/installer container headers, architecture and non-truncation.
pub fn validate_binary_bytes(label: &str, data: &[u8], binary_format: &str) -> Result<(), String> {
    match binary_format {
        "elf-x86_64" => {
            if data.len() < 64 {
                return Err(format!(
                    "{label}: truncated ELF binary ({} bytes)",
                    data.len()
                ));
            }
            if &data[0..4] != b"\x7fELF" {
                return Err(format!("{label}: not a Linux ELF binary"));
            }
            if data[4] != 2 || data[5] != 1 {
                return Err(format!("{label}: expected 64-bit little-endian ELF"));
            }
            let e_type = u16_le(data, 16).unwrap_or(0);
            if !matches!(e_type, 2 | 3) {
                return Err(format!(
                    "{label}: ELF type 0x{e_type:x} is not an executable (expected ET_EXEC or ET_DYN)"
                ));
            }
            let machine = u16_le(data, 18).unwrap_or(0);
            if machine != 0x3E {
                return Err(format!(
                    "{label}: ELF architecture 0x{machine:x} does not match x86-64"
                ));
            }
            let e_phoff = u64_le(data, 32).unwrap_or(0) as usize;
            let e_shoff = u64_le(data, 40).unwrap_or(0) as usize;
            let e_phentsize = u16_le(data, 54).unwrap_or(0) as usize;
            let e_phnum = u16_le(data, 56).unwrap_or(0) as usize;
            let e_shentsize = u16_le(data, 58).unwrap_or(0) as usize;
            let e_shnum = u16_le(data, 60).unwrap_or(0) as usize;
            if e_phnum == 0 && e_shnum == 0 {
                return Err(format!("{label}: ELF has no program or section headers"));
            }
            if e_phnum > 0 {
                let end = e_phoff.saturating_add(e_phentsize.saturating_mul(e_phnum));
                if e_phentsize < 56 || end > data.len() {
                    return Err(format!("{label}: truncated ELF program header table"));
                }
                for i in 0..e_phnum {
                    let off = e_phoff + i * e_phentsize;
                    let p_type = u32_le(data, off).unwrap_or(0);
                    let p_offset = u64_le(data, off + 8).unwrap_or(0);
                    let p_filesz = u64_le(data, off + 32).unwrap_or(0);
                    if p_type == 1
                        && p_offset
                            .checked_add(p_filesz)
                            .is_none_or(|e| e > data.len() as u64)
                    {
                        return Err(format!("{label}: truncated ELF PT_LOAD segment"));
                    }
                }
            }
            if e_shnum > 0 {
                let end = e_shoff.saturating_add(e_shentsize.saturating_mul(e_shnum));
                if e_shentsize < 64 || end > data.len() {
                    return Err(format!("{label}: truncated ELF section header table"));
                }
            }
            Ok(())
        }
        "pe-x86_64" => {
            let allow_dll = label.to_ascii_lowercase().ends_with(".dll");
            parse_pe_container(label, data, false, allow_dll).map(|_| ())
        }
        "inno-setup-x64" => inspect_inno_setup_x64(label, data).map(|_| ()),
        "macho-universal" => macho_code_sha256(label, data).map(|_| ()),
        "dmg" => {
            if data.len() < 512 {
                return Err(format!("{label}: truncated macOS disk image"));
            }
            let koly = &data[data.len() - 512..];
            if &koly[0..4] != b"koly" {
                return Err(format!(
                    "{label}: missing macOS UDIF koly trailer (truncated or invalid disk image)"
                ));
            }
            let ver = u32_be(koly, 4).unwrap_or(0);
            let hdr_sz = u32_be(koly, 8).unwrap_or(0);
            let df_off = u64_be(koly, 24).unwrap_or(0);
            let df_len = u64_be(koly, 32).unwrap_or(0);
            let xml_off = u64_be(koly, 216).unwrap_or(0);
            let xml_len = u64_be(koly, 224).unwrap_or(0);
            let body_len = (data.len() - 512) as u64;
            if ver != 4 || hdr_sz != 512 {
                return Err(format!(
                    "{label}: invalid UDIF koly header (version={ver}, header_size={hdr_sz})"
                ));
            }
            if df_off.checked_add(df_len).is_none_or(|e| e > body_len)
                || xml_len == 0
                || xml_off.checked_add(xml_len).is_none_or(|e| e > body_len)
            {
                return Err(format!(
                    "{label}: truncated UDIF DMG forks or XML plist bounds"
                ));
            }
            Ok(())
        }
        other => Err(format!("{label}: unsupported binary format {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_and_zlib_and_lzma1_decompress_cleanly() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let z_raw: &[u8] = &[
            0x78, 0x9c, 0x8b, 0x4a, 0xcd, 0xcb, 0x2c, 0xc9, 0x50, 0xa8, 0x30, 0x33, 0x49, 0xce,
            0xcf, 0x2d, 0x48, 0x2c, 0xc9, 0x4c, 0xca, 0x49, 0x55, 0xf0, 0xcc, 0xcb, 0xcb, 0x57,
            0x08, 0x4e, 0x2d, 0x29, 0x2d, 0x00, 0x00, 0xb6, 0xb3, 0x0b, 0x7a,
        ];
        let z_out = decompress_zlib(z_raw, 1024).unwrap();
        assert_eq!(z_out, b"Zenith x64compatible Inno Setup");
        let mut z_bad = z_raw.to_vec();
        *z_bad.last_mut().unwrap() ^= 1;
        assert!(decompress_zlib(&z_bad, 1024).is_err());

        let l_raw: &[u8] = &[
            0x5d, 0x00, 0x00, 0x01, 0x00, 0x00, 0x2d, 0x19, 0x49, 0xc6, 0xb1, 0x41, 0x82, 0x4b,
            0x2d, 0xe1, 0xee, 0xd6, 0xf1, 0x93, 0x0d, 0x15, 0xc1, 0x63, 0xbc, 0x99, 0xdf, 0x5f,
            0xd3, 0x9a, 0xa3, 0xa5, 0x26, 0x6b, 0xd2, 0xe9, 0xa9, 0x10, 0x73, 0xc1, 0x2e, 0xf7,
            0xff, 0xdf, 0x98, 0x00, 0x00,
        ];
        let l_out = decompress_lzma1(l_raw, 1024).unwrap();
        assert_eq!(l_out, b"Zenith x64compatible Inno Setup");
        assert!(decompress_lzma1(l_raw, 8).is_err());

        // CINFO > 7 and trailing garbage bytes rejected in zlib; lc+lp > 4 rejected in LZMA1.
        let mut z_bad_cinfo = z_raw.to_vec();
        z_bad_cinfo[0] = 0x88; // CINFO=8 (>7), CM=8
        z_bad_cinfo[1] = (31 - ((u16::from(z_bad_cinfo[0]) << 8) % 31)) as u8;
        assert!(decompress_zlib(&z_bad_cinfo, 1024).is_err());
        let mut z_trail = z_raw[..z_raw.len() - 4].to_vec();
        z_trail.push(0x00);
        z_trail.extend_from_slice(&z_raw[z_raw.len() - 4..]);
        assert!(decompress_zlib(&z_trail, 1024).is_err());
        let mut l_bad_lclp = l_raw.to_vec();
        l_bad_lclp[0] = 5 + 9; // lc=5, lp=1 -> lc+lp=6 > 4
        assert!(decompress_lzma1(&l_bad_lclp, 1024).is_err());
        let mut l_trail = l_raw.to_vec();
        l_trail.extend_from_slice(&[0xde, 0xad]);
        assert!(decompress_lzma1(&l_trail, 1024).is_err());
    }

    #[test]
    fn critic_hardening_rejects_crafted_macho_and_inno_arch_edge_cases() {
        // 1. Crafted Mach-O with ncmds = 0xFFFF_FFFF must reject cleanly without OOM/panic.
        let mut fat = Vec::new();
        fat.extend_from_slice(b"\xca\xfe\xba\xbe");
        fat.extend_from_slice(&2u32.to_be_bytes());
        let slice_off = 48u32;
        let slice_sz = 128u32;
        fat.extend_from_slice(&MACHO_CPU_X86_64.to_be_bytes());
        fat.extend_from_slice(&3u32.to_be_bytes());
        fat.extend_from_slice(&slice_off.to_be_bytes());
        fat.extend_from_slice(&slice_sz.to_be_bytes());
        fat.extend_from_slice(&12u32.to_be_bytes());
        fat.extend_from_slice(&MACHO_CPU_ARM64.to_be_bytes());
        fat.extend_from_slice(&0u32.to_be_bytes());
        fat.extend_from_slice(&(slice_off + slice_sz).to_be_bytes());
        fat.extend_from_slice(&slice_sz.to_be_bytes());
        fat.extend_from_slice(&12u32.to_be_bytes());
        for (cpu, sub) in [(MACHO_CPU_X86_64, 3u32), (MACHO_CPU_ARM64, 0u32)] {
            let mut sl = vec![0u8; slice_sz as usize];
            sl[0..4].copy_from_slice(&MACHO_MH_MAGIC_64.to_le_bytes());
            sl[4..8].copy_from_slice(&cpu.to_le_bytes());
            sl[8..12].copy_from_slice(&sub.to_le_bytes());
            sl[12..16].copy_from_slice(&MACHO_MH_EXECUTE.to_le_bytes());
            sl[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
            sl[20..24].copy_from_slice(&64u32.to_le_bytes());
            fat.extend_from_slice(&sl);
        }
        assert!(macho_code_sha256("crafted-ncmds", &fat).is_err());

        // 2. Deeply nested and repeated-not Inno arch expressions reject without stack overflow.
        let deep_parens = format!("{}x64os{}", "(".repeat(300), ")".repeat(300));
        assert!(!inno_arch_is_x64_only(&deep_parens));
        let deep_nots = format!("{}x64os", "not ".repeat(300));
        assert!(!inno_arch_is_x64_only(&deep_nots));
        let nested_33 = format!("{}x64os{}", "(".repeat(33), ")".repeat(33));
        assert!(!inno_arch_is_x64_only(&nested_33));

        // 3. ARM64-inclusive Inno arch expressions are rejected while x64-only forms pass.
        assert!(inno_arch_is_x64_only("x64compatible"));
        assert!(inno_arch_is_x64_only("x64os"));
        assert!(inno_arch_is_x64_only("x64"));
        assert!(inno_arch_is_x64_only("x64compatible and not arm64"));
        for bad in [
            "x64compatible arm64",
            "x64os or arm64",
            "x64compatible arm32compatible",
            "not x86 and not ia64",
            "arm64",
            "win64",
        ] {
            assert!(
                !inno_arch_is_x64_only(bad),
                "expected rejection for Inno arch expr {bad:?}"
            );
        }

        // 4. Banner parser matches Python INNO_VERSION_RE on suffixes like 6.4-beta / 6.3.3a.
        assert_eq!(
            parse_inno_banner_version(b"Inno Setup Setup Data (6.7.0)"),
            Some((6, 7, 0))
        );
        assert_eq!(
            parse_inno_banner_version(b"Inno Setup Setup Data (6.4-beta)"),
            Some((6, 4, 0))
        );
        assert_eq!(
            parse_inno_banner_version(b"Inno Setup Setup Data (6.3.3a)"),
            Some((6, 3, 3))
        );

        // 5. Mach-O structural checks: duplicate __LINKEDIT, __LINKEDIT nsects > 0, and
        //    unmapped trailing slice bytes are all rejected.
        let build_two_slice = |slice_bytes: &[u8]| -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(b"\xca\xfe\xba\xbe");
            out.extend_from_slice(&2u32.to_be_bytes());
            let off1 = 48u32;
            let sz = slice_bytes.len() as u32;
            out.extend_from_slice(&MACHO_CPU_X86_64.to_be_bytes());
            out.extend_from_slice(&3u32.to_be_bytes());
            out.extend_from_slice(&off1.to_be_bytes());
            out.extend_from_slice(&sz.to_be_bytes());
            out.extend_from_slice(&12u32.to_be_bytes());
            out.extend_from_slice(&MACHO_CPU_ARM64.to_be_bytes());
            out.extend_from_slice(&0u32.to_be_bytes());
            out.extend_from_slice(&(off1 + sz).to_be_bytes());
            out.extend_from_slice(&sz.to_be_bytes());
            out.extend_from_slice(&12u32.to_be_bytes());
            let mut sl1 = slice_bytes.to_vec();
            sl1[4..8].copy_from_slice(&MACHO_CPU_X86_64.to_le_bytes());
            sl1[8..12].copy_from_slice(&3u32.to_le_bytes());
            let mut sl2 = slice_bytes.to_vec();
            sl2[4..8].copy_from_slice(&MACHO_CPU_ARM64.to_le_bytes());
            sl2[8..12].copy_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&sl1);
            out.extend_from_slice(&sl2);
            out
        };
        let mk_seg = |name: &[u8], fileoff: u64, filesize: u64, nsects: u32, extra: &[u8]| {
            let cmdsize = 72u32 + extra.len() as u32;
            let mut c = vec![0u8; cmdsize as usize];
            c[0..4].copy_from_slice(&MACHO_LC_SEGMENT_64.to_le_bytes());
            c[4..8].copy_from_slice(&cmdsize.to_le_bytes());
            c[8..8 + name.len()].copy_from_slice(name);
            c[40..48].copy_from_slice(&fileoff.to_le_bytes());
            c[48..56].copy_from_slice(&filesize.to_le_bytes());
            c[64..68].copy_from_slice(&nsects.to_le_bytes());
            c[72..].copy_from_slice(extra);
            c
        };
        let mut text_sect = vec![0u8; 80];
        text_sect[0..6].copy_from_slice(b"__text");
        text_sect[16..22].copy_from_slice(b"__TEXT");
        text_sect[40..48].copy_from_slice(&16u64.to_le_bytes());
        text_sect[48..52].copy_from_slice(&384u32.to_le_bytes());

        // 5a. __LINKEDIT with nsects=1 (cmdsize 152 != 72) rejected.
        let mut cmds = Vec::new();
        cmds.extend_from_slice(&mk_seg(b"__TEXT", 0, 400, 1, &text_sect));
        cmds.extend_from_slice(&mk_seg(b"__LINKEDIT", 400, 16, 1, &[0u8; 80]));
        let mut bad_sl = vec![0u8; 416];
        bad_sl[0..4].copy_from_slice(&MACHO_MH_MAGIC_64.to_le_bytes());
        bad_sl[12..16].copy_from_slice(&MACHO_MH_EXECUTE.to_le_bytes());
        bad_sl[16..20].copy_from_slice(&2u32.to_le_bytes());
        bad_sl[20..24].copy_from_slice(&(cmds.len() as u32).to_le_bytes());
        bad_sl[32..32 + cmds.len()].copy_from_slice(&cmds);
        assert!(macho_code_sha256("linkedit-nsects", &build_two_slice(&bad_sl)).is_err());

        // 5b. Unmapped trailing bytes after __TEXT (with no __LINKEDIT covering them) rejected.
        let cmds_trail = mk_seg(b"__TEXT", 0, 400, 1, &text_sect);
        let mut trail_sl = vec![0u8; 432];
        trail_sl[0..4].copy_from_slice(&MACHO_MH_MAGIC_64.to_le_bytes());
        trail_sl[12..16].copy_from_slice(&MACHO_MH_EXECUTE.to_le_bytes());
        trail_sl[16..20].copy_from_slice(&1u32.to_le_bytes());
        trail_sl[20..24].copy_from_slice(&(cmds_trail.len() as u32).to_le_bytes());
        trail_sl[32..32 + cmds_trail.len()].copy_from_slice(&cmds_trail);
        assert!(macho_code_sha256("unmapped-tail", &build_two_slice(&trail_sl)).is_err());
    }

    #[test]
    fn real_release_probe_when_present() {
        let Ok(dir) = std::env::var("ZENITH_REAL_RELEASE_PROBE_DIR") else {
            return;
        };
        let root = std::path::PathBuf::from(dir);

        // 1. Actual 4,343,085-byte Zenith-Setup-0.1.0.exe (Inno Setup 6.7.0 LZMA1 + PE32 0x14c)
        let setup_path = root.join("Zenith-Setup-0.1.0.exe");
        let setup_bytes = std::fs::read(&setup_path).expect("read real Zenith-Setup-0.1.0.exe");
        assert_eq!(setup_bytes.len(), 4_343_085);
        assert_eq!(
            crypto::hex(&crypto::sha256(&setup_bytes)),
            "a7f55636e7fcc25002b74dc4a479b4cd03cbd7510365b042b377bbda86cffc3a"
        );
        let meta = inspect_inno_setup_x64("Zenith-Setup-0.1.0.exe", &setup_bytes)
            .expect("real Zenith-Setup-0.1.0.exe must validate as inno-setup-x64");
        assert_eq!(meta.inno_version, "6.7.0");
        assert_eq!(meta.app_name, "Zenith");
        assert_eq!(meta.app_version, "0.1.0");
        assert_eq!(meta.architectures_allowed, "x64compatible");
        assert_eq!(meta.architectures_64bit, "x64compatible");
        assert!(inno_block0_has_utf16_str(&meta.block0, r"{app}\zenith.exe"));
        assert!(inno_block0_has_utf16_str(
            &meta.block0,
            r"{app}\zenithd.exe"
        ));
        assert!(
            validate_binary_bytes("Zenith-Setup-0.1.0.exe", &setup_bytes, "inno-setup-x64").is_ok()
        );
        // Real PE32 Inno wrapper must STILL be rejected as a pe-x86_64 app binary!
        assert!(validate_binary_bytes("zenith.exe", &setup_bytes, "pe-x86_64").is_err());
        // Truncating 1 byte or appending 1 unauthenticated byte must fail!
        assert!(validate_binary_bytes(
            "trunc",
            &setup_bytes[..setup_bytes.len() - 1],
            "inno-setup-x64"
        )
        .is_err());
        let mut extra = setup_bytes.clone();
        extra.push(0);
        assert!(validate_binary_bytes("extra", &extra, "inno-setup-x64").is_err());

        // 2. Actual 3,801,833-byte Zenith-0.1.0-macos-universal.dmg
        let dmg_path = root.join("Zenith-0.1.0-macos-universal.dmg");
        let dmg_bytes = std::fs::read(&dmg_path).expect("read real DMG");
        assert_eq!(dmg_bytes.len(), 3_801_833);
        assert_eq!(
            crypto::hex(&crypto::sha256(&dmg_bytes)),
            "9111c96de32b8e72103be8126c3ce3d9b40a4e67610fb47f5781f5e4dcb8a170"
        );
        assert!(
            validate_binary_bytes("Zenith-0.1.0-macos-universal.dmg", &dmg_bytes, "dmg").is_ok()
        );
        assert!(
            validate_binary_bytes("trunc.dmg", &dmg_bytes[..dmg_bytes.len() - 1], "dmg").is_err()
        );

        // 3. Real signed universal Mach-O binaries from Zenith.app match Python's macho-code-sha256 EXACTLY!
        let mac_host = root.join("dmg-out/Zenith.app/Contents/MacOS/zenith");
        let mac_daemon = root.join("dmg-out/Zenith.app/Contents/MacOS/zenithd");
        if mac_host.is_file() && mac_daemon.is_file() {
            let h_bytes = std::fs::read(&mac_host).unwrap();
            let d_bytes = std::fs::read(&mac_daemon).unwrap();
            assert_eq!(
                macho_code_sha256("zenith", &h_bytes).unwrap(),
                "06358f7c720861c933f84ef9c71bdf8a8714ec52f05a17c789313a2c75285887"
            );
            assert_eq!(
                macho_code_sha256("zenithd", &d_bytes).unwrap(),
                "32ec8556ecd8edb747ff0cd814ecb58299048c6b3e2d0bbcee86c1c14eb9f0b9"
            );
            // Real 0.1.0 DMG Zenith.app lacks Contents/Resources/zenith-release.json ->
            // MUST remain ineligible even under Homebrew!
            let rules = crate::updates::Rules::from(
                &crate::json::parse(include_str!("../registry/updates.json")).unwrap(),
            );
            let p_old_mac = crate::updates::detect_provenance(
                &rules,
                Some(mac_daemon),
                "0.1.0",
                "macos",
                "aarch64",
                None,
                Some("homebrew"),
            );
            assert!(!p_old_mac.eligible);
            assert_eq!(p_old_mac.kind, "source");
        }

        // 4. Cross-language check: bundles staged by Python `bin/zenith-dev release --stage-target`
        //    with the real 0.1.0 Windows PE64 and macOS universal binaries are accepted by Rust's
        //    running updater (`detect_provenance`) on the exact right channel!
        let rules = crate::updates::Rules::from(
            &crate::json::parse(include_str!("../registry/updates.json")).unwrap(),
        );
        let staged_win_daemon = root.join("stage-win-real/Zenith/zenithd.exe");
        if staged_win_daemon.is_file() {
            let p = crate::updates::detect_provenance(
                &rules,
                Some(staged_win_daemon),
                "0.1.0",
                "windows",
                "x86_64",
                None,
                None,
            );
            assert!(
                p.eligible,
                "Python-staged Windows Setup must be eligible: {}",
                p.reason
            );
            assert_eq!(p.channel_id, "windows-x86_64-setup");
            assert_eq!(p.manifest_target, "windows-x86_64-setup");
            assert_eq!(p.install_mode, "os-handoff");
        }
        let staged_mac_daemon = root.join("stage-mac-real/Zenith.app/Contents/MacOS/zenithd");
        if staged_mac_daemon.is_file() {
            let p_dmg = crate::updates::detect_provenance(
                &rules,
                Some(staged_mac_daemon.clone()),
                "0.1.0",
                "macos",
                "aarch64",
                None,
                None,
            );
            assert!(
                p_dmg.eligible,
                "Python-staged macOS .app must be eligible: {}",
                p_dmg.reason
            );
            assert_eq!(p_dmg.channel_id, "macos-universal");
            assert_eq!(p_dmg.manifest_target, "macos-universal");
            assert_eq!(p_dmg.install_mode, "os-handoff");

            let p_brew = crate::updates::detect_provenance(
                &rules,
                Some(staged_mac_daemon),
                "0.1.0",
                "macos",
                "aarch64",
                None,
                Some("homebrew"),
            );
            assert!(
                p_brew.eligible,
                "Python-staged macOS .app under Homebrew must be eligible: {}",
                p_brew.reason
            );
            assert_eq!(p_brew.channel_id, "macos-homebrew");
            assert_eq!(p_brew.manifest_target, "macos-universal");
            assert_eq!(p_brew.install_mode, "package-manager");
        }
    }
}
