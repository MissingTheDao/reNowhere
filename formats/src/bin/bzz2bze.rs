//! bzz2bze <in.BZZ> <out.BZE>: a PS1 level pack as a PC level pack (formats::bzz2bze).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 3 { eprintln!("usage: bzz2bze <in.BZZ> <out.BZE>"); std::process::exit(2); }
    let data = std::fs::read(&a[1]).unwrap_or_else(|e| { eprintln!("{}: {e}", a[1]); std::process::exit(2) });
    match formats::bzz2bze::convert(&data) {
        Ok((out, rep)) => {
            if let Err(e) = std::fs::write(&a[2], out) { eprintln!("{}: {e}", a[2]); std::process::exit(2); }
            use std::io::Write;
            let mut o = std::io::stdout().lock();   // output may go to a closed pipe (head): ignore write errors
            let _ = writeln!(o, "tims {} warnings {}", rep.tims, rep.warnings.len());
            for w in rep.warnings.iter().take(20) { let _ = writeln!(o, "  {w:?}"); }
        }
        Err(e) => { eprintln!("error: {e:?}"); std::process::exit(1); }
    }
}
