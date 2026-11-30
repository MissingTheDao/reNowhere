//! Host hooks of the object pass (the pass itself, 0x447d40, and the remove 0x447a50 are generated).
use crate::mem::Mem;


/// Calls into code that is not part of this slice. The harness implements them (no-op + log for now).
pub trait Outside {
    fn carried_released(&mut self, mem: &mut Mem, obj: u32);   // 0x437650(obj)
    fn stop_voices(&mut self, mem: &mut Mem, obj: u32);        // 0x41f5d0(obj)
    fn after_remove(&mut self, mem: &mut Mem, obj: u32);       // 0x4478e0(obj)
}
