# Task: write `src/weights.rs` (Rust 2021, std only): load an ESRGAN "old architecture" 4x model from .safetensors

## File format (safetensors)
- bytes 0..8: u64 little-endian N = header length. Reject N > 1_048_576 or N + 8 > file length.
- bytes 8..8+N: UTF-8 JSON object. Keys = tensor names, values = objects {"dtype": "F32", "shape": [..ints..],
  "data_offsets": [begin, end]}; the optional key "__metadata__" maps to an object of string -> string (ignore it).
- data area starts at byte 8+N; a tensor's bytes are data[begin..end], f32 little-endian, row-major.
Write a minimal JSON parser for exactly this subset (objects, arrays, strings with \" and \\ escapes, unsigned
integers, whitespace); anything else is an error. No crates.

## Layer table (network order), names and shapes [out, in, 3, 3] (weights) and [out] (bias)
1. "model.0": out 64, in 3
2. for b in 0..23, r in 1..=3, c in 1..=5: "model.1.sub.{b}.RDB{r}.conv{c}.0": out = 32 if c < 5 else 64,
   in = 64 + 32 * (c - 1)
3. "model.1.sub.23": out 64, in 64        (trunk conv)
4. "model.3": 64, 64     5. "model.6": 64, 64     6. "model.8": 64, 64     7. "model.10": out 3, in 64
Each layer has "<name>.weight" (F32, shape [out, in, 3, 3]) and "<name>.bias" (F32, shape [out]).
Total 351 layers.

## API (exactly)
```rust
pub struct Conv { pub name: String, pub out_ch: usize, pub in_ch: usize, pub w: Vec<f32> /* out*in*9, [o][i][ky][kx] */, pub b: Vec<f32> }
pub struct Model { pub convs: Vec<Conv> }   // in the layer-table order above
/// the layer table: (name, out, in) in network order
pub fn layer_table() -> Vec<(String, usize, usize)>;
/// strict load: every table entry must exist with dtype "F32", the exact shape, offsets inside the data area and
/// end - begin == element count * 4, and no two tensors' byte ranges may overlap. Errors name the tensor:
/// Err("model.1.sub.3.RDB2.conv4.0.weight: shape [32, 160, 3, 3] expected, found [..]"). Extra tensors are an error too.
pub fn load(bytes: &[u8]) -> Result<Model, String>;
```
Include #[cfg(test)] tests: layer_table length 351 and first/last entries; a tiny synthetic file with a wrong shape
gives an error naming the tensor; header length over the cap is rejected. Output only the Rust source.
