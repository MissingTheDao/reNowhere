//! Per-step audio state record (audio gate, playrec/audiogate): one JSON object per step, driven by a static table of
//! the game's audio state (voice table, music state machine). Game-agnostic apart from the tables. Drafted by the local
//! model (spec_audiolog.md), reviewed and fixed by Claude (signed pointer values, entry separators, the test).

pub enum Kind { U8, U16, U32, Ptr }

pub struct Field {
    pub name: &'static str,
    pub off: u32,
    pub kind: Kind,
    pub ptr_base: u32,
}

pub struct Block {
    pub name: &'static str,
    pub addr: u32,
    pub count: u32,
    pub stride: u32,
    pub fields: &'static [Field],
}

pub struct Table {
    pub base_ptr: u32,
    pub blocks: &'static [Block],
}

pub trait Read {
    fn u8(&self, a: u32) -> u8;
    fn u16(&self, a: u32) -> u16;
    fn u32(&self, a: u32) -> u32;
}

// (the Read impl for crate::mem::Mem lives in crate::stephash_port since 2026-12-05: this file is also compiled into the
// original-side hook gltrace by #[path], which has no crate::mem)

pub static BUGS: Table = Table {
    base_ptr: 0x52fd00,
    blocks: &[
        Block {
            name: "music",
            addr: 0x4b2277,
            count: 1,
            stride: 0,
            fields: &[Field { name: "state", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "track",
            addr: 0x4b1c60,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U32, ptr_base: 0 }],
        },
        Block {
            name: "music2",
            addr: 0x4abf9c,
            count: 1,
            stride: 0,
            fields: &[Field { name: "word", off: 0, kind: Kind::U32, ptr_base: 0 }],
        },
        Block {
            name: "voice",
            addr: 0x4b3260,
            count: 24,
            stride: 0x14,
            fields: &[
                Field { name: "state", off: 0, kind: Kind::U16, ptr_base: 0 },
                Field { name: "src", off: 4, kind: Kind::Ptr, ptr_base: 0 },
                Field { name: "def", off: 8, kind: Kind::Ptr, ptr_base: 0x4b24c0 },
                Field { name: "vol", off: 0xc, kind: Kind::U16, ptr_base: 0 },
                Field { name: "owner", off: 0xe, kind: Kind::U8, ptr_base: 0 },
            ],
        },
        Block {
            name: "xatrack",
            addr: 0x4b322e,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "curtrack",
            addr: 0x4abf94,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U32, ptr_base: 0 }],
        },
    ],
};

pub static PS1_EU: Table = Table {
    base_ptr: 0,
    blocks: &[
        Block {
            name: "music",
            addr: 0x8006aacf,
            count: 1,
            stride: 0,
            fields: &[Field { name: "state", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "xatrack",
            addr: 0x800695ce,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "curtrack",
            addr: 0x80069549,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "musicvol",
            addr: 0x800100e6,
            count: 1,
            stride: 0,
            fields: &[Field { name: "vol", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "voice",
            addr: 0x8006b3c0,
            count: 24,
            stride: 0x14,
            fields: &[
                Field { name: "state", off: 0, kind: Kind::U16, ptr_base: 0 },
                Field { name: "src", off: 4, kind: Kind::Ptr, ptr_base: 0 },
                Field { name: "def", off: 8, kind: Kind::Ptr, ptr_base: 0x8006af28 },
                Field { name: "vol", off: 0xc, kind: Kind::U16, ptr_base: 0 },
                Field { name: "owner", off: 0xe, kind: Kind::U8, ptr_base: 0 },
            ],
        },
    ],
};

pub static PS1_US: Table = Table {
    base_ptr: 0,
    blocks: &[
        Block {
            name: "music",
            addr: 0x8006aa87,
            count: 1,
            stride: 0,
            fields: &[Field { name: "state", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "xatrack",
            addr: 0x80069586,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "curtrack",
            addr: 0x80069501,
            count: 1,
            stride: 0,
            fields: &[Field { name: "track", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "musicvol",
            addr: 0x800100e6,
            count: 1,
            stride: 0,
            fields: &[Field { name: "vol", off: 0, kind: Kind::U8, ptr_base: 0 }],
        },
        Block {
            name: "voice",
            addr: 0x8006b378,
            count: 24,
            stride: 0x14,
            fields: &[
                Field { name: "state", off: 0, kind: Kind::U16, ptr_base: 0 },
                Field { name: "src", off: 4, kind: Kind::Ptr, ptr_base: 0 },
                Field { name: "def", off: 8, kind: Kind::Ptr, ptr_base: 0x8006aee0 },
                Field { name: "vol", off: 0xc, kind: Kind::U16, ptr_base: 0 },
                Field { name: "owner", off: 0xe, kind: Kind::U8, ptr_base: 0 },
            ],
        },
    ],
};

pub fn record<M: Read>(mem: &M, t: &Table, step: u32) -> String {
    let mut result = String::new();
    result.push_str("{");
    result.push_str("\"step\":");
    result.push_str(&step.to_string());
    result.push_str(",");
    result.push_str("\"base\":");
    let base = if t.base_ptr != 0 {
        mem.u32(t.base_ptr)
    } else {
        0
    };
    result.push_str(&base.to_string());
    result.push_str(",");
    
    for block in t.blocks {
        result.push_str("\"");
        result.push_str(block.name);
        result.push_str("\":[");
        
        for i in 0..block.count {
            if i > 0 { result.push(','); }
            result.push_str("{");
            let addr = block.addr + i * block.stride;
            let mut first = true;
            for field in block.fields {
                if !first {
                    result.push_str(",");
                }
                first = false;
                result.push_str("\"");
                result.push_str(field.name);
                result.push_str("\":");
                
                let value: i64 = match field.kind {
                    Kind::U8 => mem.u8(addr + field.off) as i64,
                    Kind::U16 => mem.u16(addr + field.off) as i64,
                    Kind::U32 => mem.u32(addr + field.off) as i64,
                    // 0 -> -1; with a table base: the 8-byte entry index; else the offset from the record's base
                    Kind::Ptr => {
                        let ptr = mem.u32(addr + field.off) as i64;
                        if ptr == 0 { -1 } else if field.ptr_base != 0 { (ptr - field.ptr_base as i64).div_euclid(8) } else { ptr - base as i64 }
                    }
                };
                result.push_str(&value.to_string());
            }
            result.push_str("}");
        }
        result.push_str("],");
    }
    
    result.pop(); // Remove trailing comma
    result.push('}');
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    
    struct TestMem {
        data: HashMap<u32, u8>,
    }
    
    impl Read for TestMem {
        fn u8(&self, a: u32) -> u8 {
            *self.data.get(&a).unwrap_or(&0)
        }
        fn u16(&self, a: u32) -> u16 {
            let low = self.u8(a) as u16;
            let high = self.u8(a + 1) as u16;
            low | (high << 8)
        }
        fn u32(&self, a: u32) -> u32 {
            let b0 = self.u8(a) as u32;
            let b1 = self.u8(a + 1) as u32;
            let b2 = self.u8(a + 2) as u32;
            let b3 = self.u8(a + 3) as u32;
            b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
        }
    }
    
    static FIELDS: [Field; 2] = [
        Field { name: "v", off: 0, kind: Kind::U16, ptr_base: 0 },
        Field { name: "p", off: 0, kind: Kind::Ptr, ptr_base: 0 },
    ];
    static TBL: Table = Table { base_ptr: 0x2000, blocks: &[Block { name: "t", addr: 0x1000, count: 2, stride: 4, fields: &FIELDS }] };
    static DEFS: [Field; 1] = [Field { name: "d", off: 0, kind: Kind::Ptr, ptr_base: 0x3000 }];
    static TBL2: Table = Table { base_ptr: 0, blocks: &[Block { name: "s", addr: 0x1008, count: 1, stride: 0, fields: &DEFS }] };

    #[test]
    fn record_line() {
        let mut data = HashMap::new();
        // base [0x2000] = 0x1000; entry 0 at 0x1000 = 0x00001010 (v 0x1010 = 4112, p = 0x1010 - 0x1000 = 16);
        // entry 1 at 0x1004 = 0 (v 0, p -1); 0x1008 = 0x3018 -> index (0x3018 - 0x3000) / 8 = 3
        for (a, b) in [(0x2001u32, 0x10u8), (0x1000, 0x10), (0x1001, 0x10), (0x1008, 0x18), (0x1009, 0x30)] { data.insert(a, b); }
        let mem = TestMem { data };
        assert_eq!(record(&mem, &TBL, 42), r#"{"step":42,"base":4096,"t":[{"v":4112,"p":16},{"v":0,"p":-1}]}"#);
        assert_eq!(record(&mem, &TBL2, 7), r#"{"step":7,"base":0,"s":[{"d":3}]}"#);
    }
}
