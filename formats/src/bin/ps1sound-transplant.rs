//! ps1sound-transplant <PC pack> <PS1 pack> <out>: the PC pack with the PS1 sounds (formats::ps1transplant); test tool.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 4 { eprintln!("usage: ps1sound-transplant <PC .bze> <PS1 .BZZ> <out>"); std::process::exit(2); }
    let rd = |p: &str| std::fs::read(p).unwrap_or_else(|e| { eprintln!("{p}: {e}"); std::process::exit(2) });
    match formats::ps1transplant::transplant(&rd(&a[1]), &rd(&a[2])) {
        Ok(Some((out, rep))) => { std::fs::write(&a[3], out).expect("write"); println!("{rep:?}"); }
        Ok(None) => println!("nothing to replace"),
        Err(e) => { eprintln!("error: {e:?}"); std::process::exit(1); }
    }
}
