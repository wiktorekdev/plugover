//! Rebuild a report descriptor from Windows' HidP KDR data. Layout documented
//! by hidapi (windows/hidapi_descriptor_reconstruct.h). Read only a bounded copy
//! from the collection driver: the format is private and can change.

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub descriptor: Vec<u8>,
    // HIDP_REPORT_TYPE and report ID. Lengths include Windows' leading zero.
    pub lengths: BTreeMap<(u8, u8), usize>,
    pub longest: [usize; 3],
}

impl Layout {
    pub fn input<'a>(&self, buf: &'a [u8]) -> Option<&'a [u8]> {
        let id = *buf.first()?;
        buf.get(usize::from(id == 0)..*self.lengths.get(&(0, id))?)
    }

    pub fn join(&mut self, other: &Self) -> Option<()> {
        // A report must have one destination. Ambiguous unnumbered reports cannot
        // be combined without changing what the receiving driver sees.
        for (&key, &n) in &other.lengths {
            if self.lengths.insert(key, n).is_some() {
                return None;
            }
        }
        if self.descriptor.len() + other.descriptor.len() > 4096 {
            return None;
        }
        self.descriptor.extend(&other.descriptor);
        Some(())
    }
}

fn word(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn item(out: &mut Vec<u8>, tag: u8, value: usize) {
    if value <= 255 {
        out.extend([tag | 1, value as u8]);
    } else {
        out.push(tag | 2);
        out.extend((value as u16).to_le_bytes());
    }
}

fn collection(out: &mut Vec<u8>, page: usize, usage: usize, kind: u8) {
    item(out, 4, page);
    item(out, 8, usage);
    out.extend([0xa1, kind]);
}

fn padding(out: &mut Vec<u8>, tag: u8, bits: usize) {
    if bits > 0 {
        item(out, 0x74, 1);
        item(out, 0x94, bits);
        item(out, tag, 1);
    }
}

pub fn rebuild(bytes: &[u8]) -> Option<Layout> {
    let h = bytes.get(..44)?;
    if &h[..8] != b"HidP KDR" {
        return None;
    }
    let body = &bytes[44..];
    let (caps, links) = body.split_at_checked(word(h, 40))?;
    let links = links.get(..word(h, 42) * 16)?.as_chunks::<16>().0;
    let mut layout = Layout::default();
    let out = &mut layout.descriptor;
    collection(out, word(h, 10), word(h, 8), 1);
    for (kind, tag) in [0x80, 0x90, 0xb0].into_iter().enumerate() {
        let group = &h[16 + kind * 8..];
        let longest = word(group, 6);
        layout.longest[kind] = longest;
        let mut fields = Vec::new();
        for index in word(group, 0)..word(group, 4) {
            let c = caps.get(index * 104..(index + 1) * 104)?;
            if c[24] & 0x20 != 0 {
                continue;
            }
            let start = word(c, 8).checked_sub(1)? * 8 + c[3] as usize;
            fields.push((c[2], start, c));
        }
        fields.sort_by_key(|&(id, start, _)| (id, start));
        let mut prev = None;
        let mut end = 0;
        let mut open = Vec::new();
        for (id, start, c) in fields {
            if prev != Some(id) {
                out.extend(std::iter::repeat_n(0xc0, open.len()));
                open.clear();
                padding(out, tag, (8 - end % 8) % 8);
                if id != 0 {
                    item(out, 0x84, id.into());
                }
                end = 0;
                prev = Some(id);
            }
            let (size, count) = (word(c, 4), word(c, 6));
            if size == 0 || count == 0 || start < end || start + size * count > 4095 * 8 {
                return None;
            }
            padding(out, tag, start - end);
            end = start + size * count;
            let len = end.div_ceil(8) + 1;
            if len > longest {
                return None;
            }
            layout.lengths.insert((kind as u8, id), len);
            let mut chain = Vec::new();
            let mut at = word(c, 18);
            while at != 0 {
                if chain.len() >= 32 {
                    return None;
                }
                chain.push(at);
                at = word(links.get(at)?, 4);
            }
            chain.reverse();
            let common = chain.iter().zip(&open).take_while(|(a, b)| a == b).count();
            out.extend(std::iter::repeat_n(0xc0, open.len() - common));
            for &i in &chain[common..] {
                let link = links[i];
                collection(out, word(&link, 2), word(&link, 0), link[12]);
            }
            open = chain;
            out.push(0xa4);
            item(out, 4, word(c, 0));
            if c[24] & 16 != 0 {
                item(out, 0x18, word(c, 60));
                item(out, 0x28, word(c, 62));
            } else {
                item(out, 8, word(c, 60));
            }
            if c[24] & 4 != 0 {
                item(out, 0x14, 0);
                item(out, 0x24, 1);
            } else {
                for (prefix, off) in [(0x17, 80), (0x27, 84), (0x37, 88), (0x47, 92), (0x57, 100), (0x67, 96)] {
                    if c[off..off + 4] != [0; 4] {
                        out.push(prefix);
                        out.extend(&c[off..off + 4]);
                    }
                }
            }
            item(out, 0x74, size);
            item(out, 0x94, count);
            item(out, tag, word(c, 12));
            out.push(0xb4);
            if out.len() > 4095 {
                return None;
            }
        }
        out.extend(std::iter::repeat_n(0xc0, open.len()));
        padding(out, tag, (8 - end % 8) % 8);
    }
    out.push(0xc0);
    (!layout.lengths.is_empty() && out.len() <= 4096).then_some(layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_positions_and_lengths_round_trip() {
        let mut b = [0; 44 + 3 * 104 + 16];
        b[..8].copy_from_slice(b"HidP KDR");
        b[8] = 5;
        b[10] = 1;
        b[20] = 3;
        b[22] = 78;
        b[40..42].copy_from_slice(&312u16.to_le_bytes());
        b[42] = 1;
        for (i, (id, byte, count)) in [(49, 1, 77), (1, 4, 1), (1, 1, 2)].into_iter().enumerate() {
            let c = &mut b[44 + i * 104..];
            c[0] = 1;
            c[2] = id;
            c[4] = 8;
            c[6] = count;
            c[8] = byte;
            c[12] = 2;
            c[60] = 48;
            c[84] = 255;
        }
        let l = rebuild(&b).unwrap();
        let mut buf = [1; 78];
        assert_eq!(l.input(&buf).unwrap().len(), 5);
        buf[0] = 49;
        assert_eq!(l.input(&buf).unwrap().len(), 78);
        assert!(l.input(&buf[..77]).is_none());
        let mut sizes = BTreeMap::new();
        let (mut id, mut size, mut count) = (0, 0, 0);
        let mut it = l.descriptor.iter().copied();
        while let Some(prefix) = it.next() {
            let n = [0, 1, 2, 4][(prefix & 3) as usize];
            let value = it.by_ref().take(n).enumerate().fold(0usize, |v, (i, b)| v | (b as usize) << (8 * i));
            match prefix & !3 {
                0x84 => id = value as u8,
                0x74 => size = value,
                0x94 => count = value,
                0x80 => *sizes.entry(id).or_insert(0) += size * count,
                _ => {}
            }
        }
        assert_eq!(sizes, BTreeMap::from([(1, 32), (49, 616)]));
        assert!(rebuild(&b[..b.len() - 1]).is_none());
        b[44 + 18] = 2;
        assert!(rebuild(&b).is_none());
    }
}
