//! Edge-TTS v2 `Sec-MS-GEC` token generator.
//! Ported from the MIT-licensed `edge-tts` Python package (drm.py, version 7.4.2).

const MASK: u32 = 0xFFFF_FFFF;
const WIN_EPOCH: i64 = 11_644_473_600;

const SHA256_INITIAL: [u32; 8] = [
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
];
const SHA256_STATE: [u32; 8] = [
    0xFD9FBEA2, 0x91243CE7, 0xBE499094, 0xCD2E1E0A, 0x6C006F49, 0x04BD35AB, 0xFEB0A7E4, 0x03EFFBD2,
];
const SHA256_SCHEDULE: [u32; 14] = [
    0xEB24BF9E, 0x1558691F, 0xA0C09EE2, 0x0CFA32BA, 0xA622EE8C, 0xD1DD9491, 0xC0DD25A0,
    0xF9E70AB6, 0xF0C31573, 0x7058CE4E, 0x7188E606, 0x00E5AB33, 0xD258B060, 0x72766564,
];
const SHA256_ROUND_CONSTANTS: [u32; 64] = [
    0x428A2F98, 0x71374491, 0xB5C0FBCF, 0xE9B5DBA5, 0x3956C25B, 0x59F111F1, 0x923F82A4, 0xAB1C5ED5,
    0xD807AA98, 0x12835B01, 0x243185BE, 0x550C7DC3, 0x72BE5D74, 0x80DEB1FE, 0x9BDC06A7, 0xC19BF174,
    0xE49B69C1, 0xEFBE4786, 0x0FC19DC6, 0x240CA1CC, 0x2DE92C6F, 0x4A7484AA, 0x5CB0A9DC, 0x76F988DA,
    0x983E5152, 0xA831C66D, 0xB00327C8, 0xBF597FC7, 0xC6E00BF3, 0xD5A79147, 0x06CA6351, 0x14292967,
    0x27B70A85, 0x2E1B2138, 0x4D2C6DFC, 0x53380D13, 0x650A7354, 0x766A0ABB, 0x81C2C92E, 0x92722C85,
    0xA2BFE8A1, 0xA81A664B, 0xC24B8B70, 0xC76C51A3, 0xD192E819, 0xD6990624, 0xF40E3585, 0x106AA070,
    0x19A4C116, 0x1E376C08, 0x2748774C, 0x34B0BCB5, 0x391C0CB3, 0x4ED8AA4A, 0x5B9CCA4F, 0x682E6FF3,
    0x748F82EE, 0x78A5636F, 0x84C87814, 0x8CC70208, 0x90BEFFFA, 0xA4506CEB, 0xBEF9A3F7, 0xC67178F2,
];
const SHA256_ADJUSTMENT: u32 = 0xC9DC06A7;
const SHA256_SIGMA0_ADJUSTMENT: u32 = 0x059C0B80;
const SHA256_SIGMA1_ADJUSTMENT: u32 = 0x000B92C0;

const CS64_COEFFICIENTS: [(u32, u32); 14] = [
    (0xE82E91B1, 0xB32700D0), (0x44DE24C6, 0x88DFF51D), (0x3BEB65BC, 0x29514038),
    (0xC89C5933, 0xB328CBDF), (0x8D1EC211, 0xD405B4D5), (0x314EF5D5, 0x26E55F3C),
    (0xE92491B1, 0x607801C6), (0xF0A5B9D5, 0x82B2C1FB), (0x06064CF3, 0xFA51A3DA),
    (0xDA79FA60, 0x207CC464), (0xBED20560, 0x3C3C74F3), (0x89F9C9F8, 0xD2D14B61),
    (0x35FA38C6, 0xBB04A2C1), (0xCB49E3C6, 0xC5626167),
];
const CS64_FACTOR: u32 = 0x82893933;
const CS64_ADJUSTMENT0: u32 = 0xF2F90B1A;
const CS64_ADJUSTMENT1: u32 = 0x0B1A0000;

fn rol16(value: u32) -> u32 { value.rotate_left(16) }

fn sigma0(value: u32) -> u32 {
    let v = value as u64;
    (((v >> 7) ^ (v << 25) ^ (v >> 18) ^ (v << 14) ^ (v >> 3)) & MASK as u64) as u32
}

fn sigma1(value: u32) -> u32 {
    let v = value as u64;
    (((v >> 17) ^ (v << 15) ^ (v >> 19) ^ (v << 13) ^ (v >> 10)) & MASK as u64) as u32
}

fn sha256_rounds(state: [u32; 8], words: &[u32; 64], first_round: usize) -> [u32; 8] {
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
    let block_constants: [u32; 64] = {
        let mut arr = SHA256_ROUND_CONSTANTS;
        arr[14] = SHA256_ADJUSTMENT;
        arr
    };
    let constants: &[u32; 64] = if first_round == 14 { &block_constants } else { &SHA256_ROUND_CONSTANTS };
    let mask = MASK as u64;
    let aligned = std::cmp::min(64, ((first_round + 7) / 8) * 8);
    for index in first_round..aligned {
        let rot_e = e as u64 * 0x1_0000_0001u64;
        let rot_a = a as u64 * 0x1_0000_0001u64;
        let t1 = h as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (g ^ (e & (f ^ g))) as u64
            + constants[index] as u64
            + words[index] as u64;
        let t2 = ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22))
            + ((a & b) | (c & (a | b))) as u64;
        let new_a = ((t1 + t2) & mask) as u32;
        let new_e = ((d as u64 + t1) & mask) as u32;
        let (old_a, old_b, old_c, old_e, old_f, old_g) = (a, b, c, e, f, g);
        a = new_a;
        b = old_a;
        c = old_b;
        d = old_c;
        e = new_e;
        f = old_e;
        g = old_f;
        h = old_g;
    }
    let mut index = aligned;
    while index < 64 {
        let mut rot_e = e as u64 * 0x1_0000_0001;
        let mut rot_a = a as u64 * 0x1_0000_0001;
        let t1 = h as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (g ^ (e & (f ^ g))) as u64
            + constants[index] as u64
            + words[index] as u64;
        d = ((d as u64 + t1) & mask) as u32;
        h = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((a & b) | (c & (a | b))) as u64) & mask) as u32;

        rot_e = d as u64 * 0x1_0000_0001;
        rot_a = h as u64 * 0x1_0000_0001;
        let t1 = g as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (f ^ (d & (e ^ f))) as u64
            + constants[index + 1] as u64
            + words[index + 1] as u64;
        c = ((c as u64 + t1) & mask) as u32;
        g = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((h & a) | (b & (h | a))) as u64) & mask) as u32;

        rot_e = c as u64 * 0x1_0000_0001;
        rot_a = g as u64 * 0x1_0000_0001;
        let t1 = f as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (e ^ (c & (d ^ e))) as u64
            + constants[index + 2] as u64
            + words[index + 2] as u64;
        b = ((b as u64 + t1) & mask) as u32;
        f = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((g & h) | (a & (g | h))) as u64) & mask) as u32;

        rot_e = b as u64 * 0x1_0000_0001;
        rot_a = f as u64 * 0x1_0000_0001;
        let t1 = e as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (d ^ (b & (c ^ d))) as u64
            + constants[index + 3] as u64
            + words[index + 3] as u64;
        a = ((a as u64 + t1) & mask) as u32;
        e = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((f & g) | (h & (f | g))) as u64) & mask) as u32;

        rot_e = a as u64 * 0x1_0000_0001;
        rot_a = e as u64 * 0x1_0000_0001;
        let t1 = d as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (c ^ (a & (b ^ c))) as u64
            + constants[index + 4] as u64
            + words[index + 4] as u64;
        h = ((h as u64 + t1) & mask) as u32;
        d = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((e & f) | (g & (e | f))) as u64) & mask) as u32;

        rot_e = h as u64 * 0x1_0000_0001;
        rot_a = d as u64 * 0x1_0000_0001;
        let t1 = c as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (b ^ (h & (a ^ b))) as u64
            + constants[index + 5] as u64
            + words[index + 5] as u64;
        g = ((g as u64 + t1) & mask) as u32;
        c = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((d & e) | (f & (d | e))) as u64) & mask) as u32;

        rot_e = g as u64 * 0x1_0000_0001;
        rot_a = c as u64 * 0x1_0000_0001;
        let t1 = b as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (a ^ (g & (h ^ a))) as u64
            + constants[index + 6] as u64
            + words[index + 6] as u64;
        f = ((f as u64 + t1) & mask) as u32;
        b = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((c & d) | (e & (c | d))) as u64) & mask) as u32;

        rot_e = f as u64 * 0x1_0000_0001;
        rot_a = b as u64 * 0x1_0000_0001;
        let t1 = a as u64
            + ((rot_e >> 6) ^ (rot_e >> 11) ^ (rot_e >> 25))
            + (h ^ (f & (g ^ h))) as u64
            + constants[index + 7] as u64
            + words[index + 7] as u64;
        e = ((e as u64 + t1) & mask) as u32;
        a = ((t1 + ((rot_a >> 2) ^ (rot_a >> 13) ^ (rot_a >> 22)) + ((b & c) | (d & (b | c))) as u64) & mask) as u32;
        index += 8;
    }
    [a, b, c, d, e, f, g, h]
}

fn expand_schedule(words: &mut Vec<u32>, first_word: usize) {
    for index in first_word..64 {
        let x = words[index - 2] as u64;
        let y = words[index - 15] as u64;
        let sig1 = (x >> 17) ^ (x << 15) ^ (x >> 19) ^ (x << 13) ^ (x >> 10);
        let sig0 = (y >> 7) ^ (y << 25) ^ (y >> 18) ^ (y << 14) ^ (y >> 3);
        let val = (sig1 + words[index - 7] as u64 + sig0 + words[index - 16] as u64) & MASK as u64;
        words.push(val as u32);
    }
}

fn sha256_init(data: &[u8]) -> [u32; 8] {
    let mask = MASK as u64;
    let mut words: Vec<u32> = vec![0; 14];
    words.push(u32::from_be_bytes([0, data[0], data[1], data[2]]));
    words.push(u32::from_be_bytes([data[3], data[4], data[5], data[6]]));
    for index in 16..30 {
        let mut value = SHA256_SCHEDULE[index - 16] as u64;
        if index - 2 >= 14 {
            let mut sig = sigma1(words[index - 2]) as u64;
            if index == 16 { sig ^= SHA256_SIGMA1_ADJUSTMENT as u64; }
            value += sig;
        }
        if index - 7 >= 14 { value += words[index - 7] as u64; }
        if index - 15 >= 14 {
            let mut sig = sigma0(words[index - 15]) as u64;
            if index == 29 { sig ^= SHA256_SIGMA0_ADJUSTMENT as u64; }
            value += sig;
        }
        words.push((value & mask) as u32);
    }
    words.push(((sigma1(words[28]) as u64 + words[23] as u64 + sigma0(words[15]) as u64 + words[14] as u64 + SHA256_ADJUSTMENT as u64 - SHA256_ROUND_CONSTANTS[14] as u64) & mask) as u32);
    expand_schedule(&mut words, 31);
    let mut arr = [0u32; 64];
    arr.copy_from_slice(&words[..64]);
    let working = sha256_rounds(SHA256_STATE, &arr, 14);
    let mut out = [0u32; 8];
    for i in 0..8 { out[i] = SHA256_INITIAL[i].wrapping_add(working[i]); }
    out
}

fn sha256_digest(data: &[u8]) -> Vec<u8> {
    assert!(data.len() >= 7, "token salt must contain at least seven bytes");
    let length = 57u64 + data.len() as u64;
    let mut padded = data[7..].to_vec();
    padded.push(0x80);
    let zeros = (55u64.wrapping_sub(length) % 64) as usize;
    padded.extend(std::iter::repeat(0u8).take(zeros));
    padded.extend_from_slice(&(length * 8).to_be_bytes());
    let mut state = sha256_init(&data[..7]);
    for chunk in padded.chunks(64) {
        let mut words = [0u32; 64];
        for i in 0..16 {
            words[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        let mut vec: Vec<u32> = words[..16].to_vec();
        expand_schedule(&mut vec, 16);
        words.copy_from_slice(&vec[..64]);
        let working = sha256_rounds(state, &words, 0);
        for i in 0..8 { state[i] = state[i].wrapping_add(working[i]); }
    }
    let mut out = Vec::with_capacity(32);
    for w in state { out.extend_from_slice(&w.to_be_bytes()); }
    out
}

fn words_le4_even(data: &[u8]) -> Vec<u32> {
    let mut padded = data.to_vec();
    while padded.len() % 4 != 0 { padded.push(0); }
    if padded.is_empty() { return vec![]; }
    let mut words: Vec<u32> = padded.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if words.len() % 2 != 0 { words.push(0); }
    words
}

fn cs64_digest(data: &[u8], digest: &[u8]) -> (u32, u32) {
    let mask = MASK as u64;
    let key_a = (u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) | 1) as u64;
    let key_b = (u32::from_le_bytes([digest[4], digest[5], digest[6], digest[7]]) | 1) as u64;
    let factors = [
        (key_a * CS64_FACTOR as u64) & mask,
        (key_b * CS64_FACTOR as u64) & mask,
    ];
    let mut terms: Vec<u32> = CS64_COEFFICIENTS.iter().enumerate().map(|(i, (coef, _))| (((*coef as u64) * factors[i % 2]) & mask) as u32).collect();
    let mut offsets: Vec<u32> = CS64_COEFFICIENTS.iter().map(|(_, off)| *off).collect();
    let mut input = Vec::with_capacity(data.len() + 1);
    input.push(0u8);
    input.extend_from_slice(data);
    for (index, word) in words_le4_even(&input).into_iter().enumerate() {
        let key = if index % 2 == 0 { key_a } else { key_b };
        let mut term = (word as u64) * key;
        let mut offset = (rol16(word) as u64) * (if index % 2 == 0 { 0xEF0569FBu64 } else { 0xC31713DBu64 });
        if index == 0 {
            term += (CS64_ADJUSTMENT0 as u64) * factors[0];
            offset += CS64_ADJUSTMENT1 as u64;
        }
        terms.push((term & mask) as u32);
        offsets.push((offset & mask) as u32);
    }
    let mut swap_acc: u64 = 0;
    let mut swap_last: u64 = 0;
    let mut state: u64 = 0;
    let mut acc: u64 = 0;
    let mut index = 0;
    while index < terms.len() {
        let x = terms[index] as u64;
        let y = terms[index + 1] as u64;
        let t = rol16(((offsets[index] as u64 + x) & mask) as u32) as u64;
        let q = (t * 0x76F50F34u64) & mask;
        swap_acc += (rol16(q as u32) as u64 * 0xC3EFEA97u64 + q) & mask;
        let t = rol16(((offsets[index + 1] as u64 + y) & mask) as u32) as u64;
        let q = (t * 0x1881CE3Cu64) & mask;
        swap_last = (rol16(q as u32) as u64 * 0x35BD1EC9u64 + q) & mask;
        swap_acc = (swap_acc + swap_last) & mask;

        state = (state * key_a + x) & mask;
        state = (rol16(state as u32) as u64 * 0xCF98B111u64) & mask;
        state = (rol16(state as u32) as u64 * 0x87085B9Fu64) & mask;
        state = (rol16(state as u32) as u64 * 0x12CEB96Du64) & mask;
        state = (rol16(state as u32) as u64 * 0x257E1D83u64) & mask;
        acc += state;
        let mut t = (state * key_b + y) & mask;
        t = (rol16(t as u32) as u64 * 0xA27416F5u64) & mask;
        t = (rol16(t as u32) as u64 * 0xD38396FFu64) & mask;
        state = (rol16(((rol16(t as u32) as u64 * 0x7C932B89u64) & mask) as u32) as u64 * 0xBFA49F69u64) & mask;
        acc = (acc + state) & mask;
        index += 2;
    }
    (((swap_last ^ state) & mask) as u32, ((swap_acc ^ acc) & mask) as u32)
}

fn token_hash(data: &[u8]) -> (String, String) {
    let digest = sha256_digest(data);
    let (w0, w1) = cs64_digest(data, &digest);
    let mut cs_bytes = Vec::with_capacity(8);
    cs_bytes.extend_from_slice(&w0.to_le_bytes());
    cs_bytes.extend_from_slice(&w1.to_le_bytes());
    (hex::encode_upper(cs_bytes), hex::encode_upper(&digest))
}

pub fn generate_sec_ms_gec_v2(unix_secs: i64) -> String {
    let ticks = ((unix_secs + WIN_EPOCH) / 300) * 300 * 10_000_000i64;
    let data = format!("{ticks}6A5AA1D4EAFF4E9FB37E23D68491D6F4");
    let (cs64, sha256) = token_hash(data.as_bytes());
    format!("{cs64}-{sha256}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_edge_tts_v2_token() {
        assert_eq!(
            generate_sec_ms_gec_v2(1_699_999_800),
            "2CD23A2CA0B2595A-F3C846C370E05F9CC83ACC5F995C5F5D87A4D0F14CE8936A0F902E64099E38A2"
        );
        assert_eq!(generate_sec_ms_gec_v2(1_699_999_800 + 200), generate_sec_ms_gec_v2(1_699_999_800));
        assert_ne!(generate_sec_ms_gec_v2(1_699_999_800), generate_sec_ms_gec_v2(1_699_999_800 + 300));
    }
}
