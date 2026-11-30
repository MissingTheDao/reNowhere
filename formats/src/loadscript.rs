
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// '-E' prologue entries: the byte after each 'E'
    E(u8),
    /// '-' section: code, then (opcode, argument bytes) in order
    Section { code: u8, entries: Vec<(u8, Vec<u8>)> },
    /// ',' (lay out pools, load chunk type 4)
    Layout,
    /// 'K' (load the language chunk)
    Language,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    UnknownOpcode { section: u8, opcode: u8, at: usize },
    UnknownTopLevel { byte: u8, at: usize },
    BadEBlock { byte: u8, at: usize },
    Truncated,
}

/// Argument size of `opcode` in section `code` (None = unknown).
pub fn arg_size(code: u8, opcode: u8) -> Option<usize> {
    match code {
        0x00 => match opcode {
            0x01 => Some(8),
            0x02 => Some(8),
            0x04 => Some(8),
            0x44 => Some(12),
            0x4c => Some(48),
            0x4d => Some(48),
            _ => None,
        },
        0x05 => match opcode {
            0x06 => Some(3),
            _ => None,
        },
        0x07 | 0x08 | 0x0a => match opcode {
            0x0b => Some(4),
            0x0c => Some(4),
            0x0f => Some(2),
            0x10 => Some(12),
            0x11 => Some(6),
            0x12 => Some(12),
            0x13 => Some(1),
            0x15 => Some(1),
            0x16 => Some(8),
            0x17 => Some(36),
            0x18 => Some(16),
            0x19 => Some(4),
            0x1a => Some(4),
            0x1b => Some(6),
            0x1c => Some(8),
            0x1d => Some(4),
            0x1e => Some(2),
            0x1f => Some(1),
            0x27 => Some(4),
            0x30 => Some(32),
            0x31 => Some(32),
            0x32 => Some(12),
            0x34 => Some(24),
            0x35 => Some(40),
            0x38 => Some(2),
            0x39 => Some(2),
            0x3a => Some(4),
            0x41 => Some(20),
            0x42 => Some(6),
            0x46 => Some(2),
            _ => None,
        },
        0x09 => match opcode {
            0x10 => Some(12),
            0x11 => Some(6),
            0x16 => Some(8),
            0x1c => Some(8),
            0x1f => Some(1),
            0x33 => Some(32),
            _ => None,
        },
        0x20 => match opcode {
            0x10 => Some(12),
            0x11 => Some(6),
            0x12 => Some(12),
            0x21 => Some(4),
            0x24 => Some(8),
            0x39 => Some(2),
            0x43 => Some(1),
            _ => None,
        },
        0x22 => match opcode {
            0x0d => Some(12),
            0x24 => Some(8),
            0x25 => Some(8),
            0x26 => Some(4),
            0x27 => Some(4),
            0x28 => Some(3),
            0x3f => Some(12),
            0x40 => Some(8),
            _ => None,
        },
        0x29 => match opcode {
            0x2a => Some(8),
            _ => None,
        },
        0x36 => match opcode {
            0x37 => Some(8),
            _ => None,
        },
        0x3b => match opcode {
            0x2b => Some(12),
            0x3c => Some(4),
            0x3d => Some(6),
            0x3e => Some(28),
            _ => None,
        },
        0x47 => match opcode {
            0x48 => Some(8),
            _ => None,
        },
        0x49 => match opcode {
            0x4a => Some(48),
            _ => None,
        },
        _ => None,
    }
}

/// -> (items, bytes consumed including the final '/').
pub fn parse(b: &[u8]) -> Result<(Vec<Item>, usize), ScriptError> {
    let mut items: Vec<Item> = Vec::new();
    let mut i = 0;

    // Optional prologue: starts with '-E'
    if b.len() >= 2 && b[0] == b'-' && b[1] == b'E' {
        i = 1;
        while i < b.len() {
            if b[i] == b'.' {
                i += 1; // consume dot
                break;
            }
            if b[i] != b'E' {
                return Err(ScriptError::BadEBlock { byte: b[i], at: i });
            }
            i += 1;
            if i >= b.len() {
                return Err(ScriptError::Truncated);
            }
            items.push(Item::E(b[i]));
            i += 1;
        }
    }

    // Main loop until '/'
    while i < b.len() {
        if b[i] == b'/' {
            return Ok((items, i + 1));
        }
        let c = b[i];
        i += 1;

        match c {
            b',' => {
                items.push(Item::Layout);
            }
            b'K' => {
                items.push(Item::Language);
            }
            b'-' => {
                if i >= b.len() {
                    return Err(ScriptError::Truncated);
                }
                let code = b[i];
                i += 1;
                let mut entries: Vec<(u8, Vec<u8>)> = Vec::new();
                loop {
                    if i >= b.len() {
                        return Err(ScriptError::Truncated);
                    }
                    if b[i] == b'.' {
                        i += 1; // consume dot
                        break;
                    }
                    let op = b[i];
                    i += 1;

                    let n = match arg_size(code, op) {
                        Some(n) => n,
                        None => return Err(ScriptError::UnknownOpcode { section: code, opcode: op, at: i - 1 }),
                    };

                    if i + n > b.len() {
                        return Err(ScriptError::Truncated);
                    }
                    let args = b[i..i + n].to_vec();
                    i += n;
                    entries.push((op, args));
                }
                items.push(Item::Section { code, entries });
            }
            _ => {
                return Err(ScriptError::UnknownTopLevel { byte: c, at: i - 1 });
            }
        }
    }

    // If we exit the loop without finding '/', it's truncated
    Err(ScriptError::Truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prologue_and_specials() {
        // b"-E\x05.,K/"
        // -E\x05 is 3 bytes. '.' is 1 byte. ',' is 1 byte. 'K' is 1 byte. '/' is 1 byte. Total 7.
        let input = b"-E\x05.,K/";
        let (items, consumed) = parse(input).unwrap();
        assert_eq!(consumed, 7);
        assert_eq!(items, vec![
            Item::E(5),
            Item::Layout,
            Item::Language,
        ]);
    }

    #[test]
    fn test_section() {
        // b"-\x29\x2a12345678./"
        // '-' is 1, code 0x29 is 1, op 0x2a is 1, args 8 bytes, '.' is 1, '/' is 1. Total 13.
        let input = b"-\x29\x2a12345678./";
        let (items, consumed) = parse(input).unwrap();
        assert_eq!(consumed, 13);
        assert_eq!(items, vec![
            Item::Section {
                code: 0x29,
                entries: vec![(0x2a, b"12345678".to_vec())],
            },
        ]);
    }

    #[test]
    fn test_unknown_opcode() {
        // Section 0x29, opcode 0x01 is unknown
        let input = b"-\x29\x01./";
        let res = parse(input);
        match res {
            Err(ScriptError::UnknownOpcode { section: 0x29, opcode: 0x01, at: 2 }) => {},
            other => panic!("Expected UnknownOpcode, got {:?}", other),
        }
    }

    #[test]
    fn test_truncated_section() {
        // Section 0x29, opcode 0x2a needs 8 bytes, but only 3 provided
        let input = b"-\x29\x2a123";
        let res = parse(input);
        match res {
            Err(ScriptError::Truncated) => {},
            other => panic!("Expected Truncated, got {:?}", other),
        }
    }
    
    #[test]
    fn test_unknown_top_level() {
        let input = b"X/";
        let res = parse(input);
        match res {
            Err(ScriptError::UnknownTopLevel { byte: b'X', at: 0 }) => {},
            other => panic!("Expected UnknownTopLevel, got {:?}", other),
        }
    }

    #[test]
    fn test_empty_script() {
        let input = b"/";
        let (items, consumed) = parse(input).unwrap();
        assert_eq!(consumed, 1);
        assert!(items.is_empty());
    }
    
    #[test]
    fn test_truncated_prologue() {
        let input = b"-E";
        let res = parse(input);
        match res {
            Err(ScriptError::Truncated) => {},
            other => panic!("Expected Truncated, got {:?}", other),
        }
    }
}
