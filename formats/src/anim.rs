use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub part: u16,
    pub kind: u8,
    pub flags: u8,
    pub words: Vec<u32>, // words incl. the command word
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub head: u32,
    pub flags: u32,
    pub commands: Vec<Command>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anim {
    pub a: u16,
    pub b: u16,
    pub frames: Vec<Frame>,
    pub c: u16,
    pub used: usize,
    pub size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnimError {
    ZeroLength(usize),
    Truncated,
}

impl fmt::Display for AnimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnimError::ZeroLength(off) => write!(f, "Zero-length command at offset {}", off),
            AnimError::Truncated => write!(f, "Truncated animation block"),
        }
    }
}

/// Block at off of `size` bytes: 8-byte header (u16 a, u16 b, u16 frames, u16 c); per frame u32 head (command count
/// = head >> 16), u32 flags, then commands: word w: part = w & 0xffff, kind = (w >> 16) & 0xf, flags = (w >> 20) & 0xf,
/// length in u32 words = w >> 24 (including w; 0 -> ZeroLength(offset relative to off)). used = bytes consumed.
pub fn parse(b: &[u8], off: usize, size: usize) -> Result<Anim, AnimError> {
    let end = off.checked_add(size).ok_or(AnimError::Truncated)?;
    if b.len() < end {
        return Err(AnimError::Truncated);
    }

    let header_end = off.checked_add(8).ok_or(AnimError::Truncated)?;
    let a = u16::from_le_bytes(b[off..off + 2].try_into().unwrap());
    let b_val = u16::from_le_bytes(b[off + 2..off + 4].try_into().unwrap());
    let num_frames = u16::from_le_bytes(b[off + 4..off + 6].try_into().unwrap());
    let c = u16::from_le_bytes(b[off + 6..off + 8].try_into().unwrap());

    let mut p = header_end;
    let mut frames = Vec::with_capacity(num_frames as usize);

    for _ in 0..num_frames {
        if p > end - 8 {
            return Err(AnimError::Truncated);
        }
        let head = u32::from_le_bytes(b[p..p + 4].try_into().unwrap());
        let flags = u32::from_le_bytes(b[p + 4..p + 8].try_into().unwrap());
        p += 8;

        let count = (head >> 16) as usize;
        let mut cmds = Vec::with_capacity(count);

        for _ in 0..count {
            if p > end - 4 {
                return Err(AnimError::Truncated);
            }
            let w = u32::from_le_bytes(b[p..p + 4].try_into().unwrap());
            let len_words = (w >> 24) as usize;

            if len_words == 0 {
                return Err(AnimError::ZeroLength(p - off));
            }

            let data_end = p.checked_add(4 * len_words).ok_or(AnimError::Truncated)?;
            if data_end > end {
                return Err(AnimError::Truncated);
            }

            let words = b[p..data_end]
                .chunks_exact(4)
                .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
                .collect();

            cmds.push(Command {
                part: w as u16,
                kind: ((w >> 16) & 0xf) as u8,
                flags: ((w >> 20) & 0xf) as u8,
                words,
            });

            p = data_end;
        }

        frames.push(Frame {
            head,
            flags,
            commands: cmds,
        });
    }

    Ok(Anim {
        a,
        b: b_val,
        frames,
        c,
        used: p - off,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_anim() {
        // Header: a=0, b=0, frames=1, c=0
        let mut buf = vec![0; 8];
        buf[0..2].copy_from_slice(&0u16.to_le_bytes());
        buf[2..4].copy_from_slice(&0u16.to_le_bytes());
        buf[4..6].copy_from_slice(&1u16.to_le_bytes());
        buf[6..8].copy_from_slice(&0u16.to_le_bytes());

        // Frame: head = (2 << 16) (two commands), flags = 0  -- review fix: the spec's two commands
        buf.extend_from_slice(&(2u32 << 16).to_le_bytes()); // head
        buf.extend_from_slice(&0u32.to_le_bytes());         // flags

        // Command 1: 0x0100_0005 -> part=5, kind=0, flags=0, len=1
        buf.extend_from_slice(&0x0100_0005u32.to_le_bytes());

        // Command 2: 0x0201_0007 -> part=7, kind=1, flags=0, len=2
        // Followed by one extra word (padding/data)
        buf.extend_from_slice(&0x0201_0007u32.to_le_bytes());
        buf.extend_from_slice(&0xDEAD_BEEFu32.to_le_bytes());

        let result = parse(&buf, 0, buf.len()).unwrap();

        assert_eq!(result.a, 0);
        assert_eq!(result.b, 0);
        assert_eq!(result.c, 0);
        assert_eq!(result.used, 28); // 8 (header) + 8 (frame head/flags) + 4 (cmd1) + 8 (cmd2 + pad)
        assert_eq!(result.size, buf.len());
        assert_eq!(result.frames.len(), 1);

        let frame = &result.frames[0];
        assert_eq!(frame.head, 2 << 16);
        assert_eq!(frame.flags, 0);
        assert_eq!(frame.commands.len(), 2);

        assert_eq!(frame.commands[0].part, 5);
        assert_eq!(frame.commands[0].kind, 0);
        assert_eq!(frame.commands[0].flags, 0);
        assert_eq!(frame.commands[0].words, vec![0x0100_0005]);

        assert_eq!(frame.commands[1].part, 7);
        assert_eq!(frame.commands[1].kind, 1);
        assert_eq!(frame.commands[1].flags, 0);
        assert_eq!(frame.commands[1].words, vec![0x0201_0007, 0xDEAD_BEEF]);
    }

    #[test]
    fn test_zero_length_command() {
        let mut buf = vec![0; 8];
        buf[4..6].copy_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&(1u32 << 16).to_le_bytes()); // review fix: one command, whose length is 0
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0x0000_0000u32.to_le_bytes()); // len 0

        let res = parse(&buf, 0, buf.len());
        assert!(matches!(res, Err(AnimError::ZeroLength(_))));
    }

    #[test]
    fn test_truncated_header() {
        let buf = vec![0; 4];
        let res = parse(&buf, 0, 8);
        assert!(matches!(res, Err(AnimError::Truncated)));
    }

    #[test]
    fn test_truncated_command_data() {
        let mut buf = vec![0; 8];
        buf[4..6].copy_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&(1u32 << 16).to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0x0200_0002u32.to_le_bytes()); // review fix: len 2 (w >> 24), needs 8 bytes, only 4 available

        let res = parse(&buf, 0, buf.len());
        assert!(matches!(res, Err(AnimError::Truncated)));
    }
}
